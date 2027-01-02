//! Spell card effect handlers.

use mk_data::cards::{CARD_BANNER_OF_FEAR, CARD_CHARM, CARD_CURE, CARD_WINGS_OF_WIND, CARD_WOUND};
use mk_types::effect::*;
use mk_types::enums::*;
use mk_types::ids::{CardId, CombatInstanceId};
use mk_types::modifier::*;
use mk_types::pending::{ActivePending, ChoiceResolution, DeferredPending, PendingChoice};
use mk_types::state::*;

use super::{ResolveChoiceError, ResolveResult};
use super::utils::*;
use crate::mana::crystal_count;
use crate::undo::UndoStack;

// =============================================================================
// Spell effect handlers
// =============================================================================

/// Energy Flow / Energy Steal: ready one of the caster's spent units (any level), optionally
/// healing one wound on it (`heal == true`). If a unit was readied, sequentially offer to spend
/// one ready unit in each other active player's unit area (level <= II basic, level <= III powered).
pub(super) fn apply_energy_flow(state: &mut GameState, player_idx: usize, heal: bool) -> ResolveResult {
    let max_level = energy_flow_rival_max_level(heal);
    let eligible: Vec<usize> = state.players[player_idx]
        .units
        .iter()
        .enumerate()
        .filter(|(_, u)| {
            u.state == UnitState::Spent
                && crate::unit_eligibility::is_unit_allowed_by_maze_restriction(
                    state,
                    player_idx,
                    u.instance_id.as_str(),
                )
        })
        .map(|(i, _)| i)
        .collect();

    resolve_eligible_noop_choice(
        eligible,
        |unit_idx| {
            ready_caster_unit_for_energy_flow(state, player_idx, unit_idx, heal);
            let rivals = energy_flow_rival_order(state, player_idx);
            match next_energy_flow_rival_choice(state, &rivals, max_level) {
                Some((options, resolution)) => ResolveResult::NeedsChoiceWith(options, resolution),
                None => ResolveResult::Applied,
            }
        },
        |eligible_unit_indices| ChoiceResolution::EnergyFlowTarget {
            eligible_unit_indices,
            heal,
        },
    )
}

pub(super) fn energy_flow_rival_max_level(heal: bool) -> u8 {
    if heal { 3 } else { 2 }
}

/// Ready the caster's selected Energy Flow unit and, on Energy Steal (`heal == true`),
/// heal one wound and record it in `units_healed_this_turn`.
pub(super) fn ready_caster_unit_for_energy_flow(
    state: &mut GameState,
    player_idx: usize,
    unit_idx: usize,
    heal: bool,
) {
    let player = &mut state.players[player_idx];
    if let Some(unit) = player.units.get_mut(unit_idx) {
        unit.state = UnitState::Ready;
        if heal && unit.heal_one_wound() {
            let iid = unit.instance_id.clone();
            if !player.units_healed_this_turn.contains(&iid) {
                player.units_healed_this_turn.push(iid);
            }
        }
    }
}

/// Collect active (non-eliminated) rival player indices in deterministic cyclic `turn_order`
/// starting after `caster_idx`, reusing `cooperative_assault::round_order_participants`.
/// Falls back to ascending `player_idx` for synthetic states whose `turn_order` omits players.
fn active_rival_indices_in_turn_order(state: &GameState, caster_idx: usize) -> Vec<usize> {
    let caster_id = &state.players[caster_idx].id;
    let active_rival_ids: std::collections::BTreeSet<&mk_types::ids::PlayerId> =
        crate::end_turn::active_players(state)
            .map(|p| &p.id)
            .filter(|id| *id != caster_id)
            .collect();
    if active_rival_ids.is_empty() {
        return Vec::new();
    }

    let mut ordered = Vec::with_capacity(active_rival_ids.len());
    let mut seen = std::collections::BTreeSet::new();

    if let Some(caster_pos) = state.turn_order.iter().position(|id| id == caster_id) {
        for idx in crate::cooperative_assault::round_order_participants(
            state,
            caster_pos + 1,
            |id| active_rival_ids.contains(id),
        ) {
            if seen.insert(idx) {
                ordered.push(idx);
            }
        }
    }

    for (idx, player) in state.players.iter().enumerate() {
        if idx != caster_idx
            && !player.flags.contains(PlayerFlags::ELIMINATED)
            && seen.insert(idx)
        {
            ordered.push(idx);
        }
    }

    ordered
}

/// Collect active (non-eliminated) rival players in deterministic cyclic `turn_order`
/// starting after `caster_idx`. Falls back to ascending `player_idx` for synthetic states
/// whose `turn_order` omits some or all players.
pub(super) fn energy_flow_rival_order(
    state: &GameState,
    caster_idx: usize,
) -> Vec<mk_types::ids::PlayerId> {
    active_rival_indices_in_turn_order(state, caster_idx)
        .into_iter()
        .map(|idx| state.players[idx].id.clone())
        .collect()
}

/// Advance through `remaining_rival_ids` to the next active rival holding at least one
/// ready unit with `level <= max_level`, building `[Skip, ...eligible_units]` options.
pub(super) fn next_energy_flow_rival_choice(
    state: &GameState,
    remaining_rival_ids: &[mk_types::ids::PlayerId],
    max_level: u8,
) -> Option<(Vec<CardEffect>, ChoiceResolution)> {
    for (idx, rival_id) in remaining_rival_ids.iter().enumerate() {
        let Some(rival) = state
            .players
            .iter()
            .find(|p| &p.id == rival_id && !p.flags.contains(PlayerFlags::ELIMINATED))
        else {
            continue;
        };
        let eligible_unit_indices: Vec<usize> = rival
            .units
            .iter()
            .enumerate()
            .filter(|(_, u)| u.state == UnitState::Ready && u.level <= max_level)
            .map(|(i, _)| i)
            .collect();
        if eligible_unit_indices.is_empty() {
            continue;
        }
        let options = vec![CardEffect::Noop; 1 + eligible_unit_indices.len()];
        let resolution = ChoiceResolution::EnergyFlowSpendRivalUnit {
            rival_player_id: rival_id.clone(),
            eligible_unit_indices,
            remaining_rival_ids: remaining_rival_ids[idx + 1..].to_vec(),
            max_level,
        };
        return Some((options, resolution));
    }
    None
}

/// Basic colors Mana Bolt can be paid with right now, filtered by `is_payable`.
/// Mana Bolt is usable only in Combat (Mana Bolt S1).
pub(super) fn mana_bolt_payable_colors(
    state: &GameState,
    is_payable: impl Fn(ManaColor) -> bool,
) -> impl Iterator<Item = BasicManaColor> {
    let in_combat = crate::pvp::is_in_any_combat(state);
    ALL_BASIC_MANA_COLORS
        .into_iter()
        .filter(move |&color| in_combat && is_payable(ManaColor::from(color)))
}

/// Mana Bolt: pay a second basic-color mana → attack based on its color (Mana Bolt S1).
/// Blue=Melee Ice base, Red=Melee ColdFire base-1, White=Ranged Ice base-2, Green=Siege Ice base-3.
/// Any token, crystal or usable Source die pays, and Gold stands in for a basic
/// color when allowed (Mana S4/S12). The source for the chosen color is picked by
/// the shared payment priority in `mana::select_mana_payment`.
pub(super) fn apply_mana_bolt(state: &mut GameState, player_idx: usize, base_value: u32) -> ResolveResult {
    let token_opts: Vec<_> = mana_bolt_payable_colors(state, |color| {
        crate::mana::can_afford_for_current_mode(state, player_idx, color)
    })
    .map(|color| {
        let (ct, elem, value) = mana_bolt_params(color, base_value);
        (ManaColor::from(color), ct, elem, value)
    })
    .collect();
    let options = token_opts
        .iter()
        .map(|&(_, ct, elem, value)| CardEffect::GainAttack {
            amount: value,
            combat_type: ct,
            element: attack_element_to_element(elem),
        })
        .collect();

    resolve_choice_options(
        token_opts,
        options,
        |(color, _, _, _), effect| match crate::mana::consume_mana_cost(state, player_idx, color) {
            Some(consumed_color) => {
                ResolveResult::DecomposedWithManaSpent(vec![effect], consumed_color)
            }
            None => ResolveResult::Skipped,
        },
        |token_options| ChoiceResolution::ManaBoltTokenSelect { token_options },
    )
}

/// Get Mana Bolt parameters for a given color.
pub(super) fn mana_bolt_params(color: BasicManaColor, base: u32) -> (CombatType, AttackElement, u32) {
    match color {
        BasicManaColor::Blue => (CombatType::Melee, AttackElement::Ice, base),
        BasicManaColor::Red => (
            CombatType::Melee,
            AttackElement::ColdFire,
            base.saturating_sub(1),
        ),
        BasicManaColor::White => (
            CombatType::Ranged,
            AttackElement::Ice,
            base.saturating_sub(2),
        ),
        BasicManaColor::Green => (
            CombatType::Siege,
            AttackElement::Ice,
            base.saturating_sub(3),
        ),
    }
}

/// Convert AttackElement to Element.
pub(super) fn attack_element_to_element(ae: AttackElement) -> Element {
    match ae {
        AttackElement::Physical => Element::Physical,
        AttackElement::Fire => Element::Fire,
        AttackElement::Ice => Element::Ice,
        AttackElement::ColdFire => Element::ColdFire,
    }
}

/// Return the crystal colors granted when discarding `def`:
/// - `[]` for all Artifacts (including colored Rings) and colorless cards (4-color choice)
/// - `[c]` for single-color cards (immediate gain)
/// - `[c1, c2]` for UE dual-color AAs (2-color choice)
pub(super) fn discard_crystal_colors(
    def: &mk_data::cards::CardDefinition,
) -> arrayvec::ArrayVec<BasicManaColor, 2> {
    if def.card_type == DeedCardType::Artifact {
        arrayvec::ArrayVec::new()
    } else {
        mk_data::cards::card_colors(def.id)
    }
}

/// Crystal choice options for the supplied basic colors in order.
pub(super) fn crystal_choice_options(colors: &[BasicManaColor]) -> Vec<CardEffect> {
    colors
        .iter()
        .map(|&color| CardEffect::GainCrystal { color: Some(color) })
        .collect()
}

/// 4-color crystal choice options in canonical `ALL_BASIC_MANA_COLORS` order.
pub(super) fn four_color_crystal_options() -> Vec<CardEffect> {
    crystal_choice_options(&ALL_BASIC_MANA_COLORS)
}

fn non_wound_hand_cards(player: &PlayerState) -> Vec<CardId> {
    player
        .hand
        .iter()
        .filter(|c| c.as_str() != CARD_WOUND)
        .cloned()
        .collect()
}

fn active_savage_harvesting_info(
    state: &GameState,
    player_idx: usize,
) -> Option<(bool, Option<CardId>)> {
    let player_id = &state.players[player_idx].id;
    let mut has_unlimited = false;
    let mut has_limited = false;
    let mut source_card_id = None;
    for modifier in &state.active_modifiers {
        if !crate::modifiers::modifier_applies_to_player(modifier, player_id) {
            continue;
        }
        if let ModifierEffect::SavageHarvesting { remaining } = modifier.effect {
            if source_card_id.is_none() {
                if let ModifierSource::Card { ref card_id, .. } = modifier.source {
                    source_card_id = Some(card_id.clone());
                }
            }
            match remaining {
                None => has_unlimited = true,
                Some(n) if n > 0 => has_limited = true,
                Some(_) => {}
            }
        }
    }
    if !has_unlimited && !has_limited {
        return None;
    }
    // Only consume a limited Basic charge when no unlimited Powered charge covers this turn.
    Some((!has_unlimited, source_card_id))
}

/// Decrement (or remove at 1) the first remaining finite `SavageHarvesting` charge for `player_idx`.
pub(super) fn consume_one_savage_harvesting(state: &mut GameState, player_idx: usize) {
    let player_id = state.players[player_idx].id.clone();
    let Some(pos) = state.active_modifiers.iter().position(|modifier| {
        crate::modifiers::modifier_applies_to_player(modifier, &player_id)
            && matches!(
                modifier.effect,
                ModifierEffect::SavageHarvesting { remaining: Some(n) } if n > 0
            )
    }) else {
        return;
    };
    if let ModifierEffect::SavageHarvesting {
        remaining: Some(ref mut n),
    } = state.active_modifiers[pos].effect
    {
        if *n <= 1 {
            state.active_modifiers.remove(pos);
        } else {
            *n -= 1;
        }
    }
}

/// Trigger Savage Harvesting after a normal hex move succeeds.
/// Defers behind an active blocking pending (e.g. `ChallengeRampagingSelection`) rather than
/// overwriting it. When moving into a rival-owned Keep or Mage Tower initiates PvP combat,
/// `immediate_blocking_pending_player_idx` lets the aggressor resolve `DiscardForCrystalSelect`
/// before `DefenderAttendance` proceeds.
pub(crate) fn trigger_savage_harvesting(state: &mut GameState, player_idx: usize) {
    let Some((consume_savage_harvesting, source_card_id)) =
        active_savage_harvesting_info(state, player_idx)
    else {
        return;
    };
    let eligible_card_ids = non_wound_hand_cards(&state.players[player_idx]);
    if eligible_card_ids.is_empty() {
        return;
    }
    if state.players[player_idx].pending.active.is_some() {
        let deferred = &mut state.players[player_idx].pending.deferred;
        if !deferred
            .iter()
            .any(|d| matches!(d, DeferredPending::SavageHarvesting))
            && !deferred.is_full()
        {
            deferred.push(DeferredPending::SavageHarvesting);
        }
        return;
    }
    let options = vec![CardEffect::Noop; eligible_card_ids.len() + 1];
    state.players[player_idx].pending.active = Some(ActivePending::Choice(PendingChoice {
        card_id: source_card_id,
        skill_id: None,
        unit_instance_id: None,
        options,
        continuation: Vec::new(),
        movement_bonus_applied: false,
        resolution: ChoiceResolution::DiscardForCrystalSelect {
            eligible_card_ids,
            optional: true,
            consume_savage_harvesting,
        },
    }));
}

/// Promote a deferred `SavageHarvesting` trigger once `ChallengeRampagingSelection` finishes.
pub(crate) fn promote_deferred_savage_harvesting(state: &mut GameState, player_idx: usize) {
    if state.players[player_idx].pending.active.is_some() {
        return;
    }
    let Some(pos) = state.players[player_idx]
        .pending
        .deferred
        .iter()
        .position(|d| matches!(d, DeferredPending::SavageHarvesting))
    else {
        return;
    };
    state.players[player_idx].pending.deferred.remove(pos);
    trigger_savage_harvesting(state, player_idx);
}

/// DiscardForCrystal: discard a non-wound card from hand to gain a crystal of card's color.
pub(super) fn apply_discard_for_crystal(
    state: &mut GameState,
    player_idx: usize,
    optional: bool,
) -> ResolveResult {
    let eligible = non_wound_hand_cards(&state.players[player_idx]);

    if eligible.is_empty() {
        // No eligible cards — skip (whether optional or not, nothing to discard)
        return ResolveResult::Skipped;
    }

    // Build options: one Noop per eligible card, plus skip if optional
    let mut options: Vec<CardEffect> = Vec::new();
    let mut card_ids: Vec<CardId> = Vec::new();

    if optional {
        options.push(CardEffect::Noop); // index 0 = skip
    }

    for cid in &eligible {
        options.push(CardEffect::Noop);
        card_ids.push(cid.clone());
    }

    if options.len() == 1 && !optional {
        // Only one card, auto-select
        let cid = &card_ids[0];
        let player = &mut state.players[player_idx];
        if let Some(idx) = player.hand.iter().position(|c| c == cid) {
            let removed = player.hand.remove(idx);
            player.discard.push(removed);
            player
                .flags
                .insert(PlayerFlags::DISCARDED_CARD_THIS_TURN);
        }
        if let Some(def) = mk_data::cards::get_card(cid.as_str()) {
            let colors = discard_crystal_colors(&def);
            match colors.as_slice() {
                [only] => {
                    crate::mana::gain_crystal(&mut state.players[player_idx], *only);
                }
                // Artifact (colorless or colored Ring) or colorless card — 4-color choice
                [] => return ResolveResult::NeedsChoice(four_color_crystal_options()),
                // Dual-color card — 2-color choice
                multi => return ResolveResult::NeedsChoice(crystal_choice_options(multi)),
            }
        }
        return ResolveResult::Applied;
    }

    ResolveResult::NeedsChoiceWith(
        options,
        ChoiceResolution::DiscardForCrystalSelect {
            eligible_card_ids: card_ids,
            optional,
            consume_savage_harvesting: false,
        },
    )
}

/// Sacrifice (Offering powered): choose crystal pair combo → convert to tokens + attack per pair.
pub(super) fn apply_sacrifice(state: &mut GameState, player_idx: usize) -> ResolveResult {
    if !crate::pvp::is_in_any_combat(state) {
        // Sacrifice produces attacks — only in combat
        return ResolveResult::Skipped;
    }

    let player = &state.players[player_idx];
    let c = &player.crystals;

    // Build pair options: (color_a, color_b, combat_type, element, attack_per_pair, pair_count)
    let mut pair_options: Vec<(
        BasicManaColor,
        BasicManaColor,
        CombatType,
        AttackElement,
        u32,
        u32,
    )> = Vec::new();

    let pairs = [
        (
            BasicManaColor::Green,
            BasicManaColor::Red,
            CombatType::Siege,
            AttackElement::Fire,
            4u32,
        ),
        (
            BasicManaColor::Green,
            BasicManaColor::Blue,
            CombatType::Siege,
            AttackElement::Ice,
            4,
        ),
        (
            BasicManaColor::White,
            BasicManaColor::Red,
            CombatType::Ranged,
            AttackElement::Fire,
            6,
        ),
        (
            BasicManaColor::White,
            BasicManaColor::Blue,
            CombatType::Ranged,
            AttackElement::Ice,
            6,
        ),
    ];

    for &(a, b, ct, elem, atk) in &pairs {
        let count_a = crystal_count(c, a);
        let count_b = crystal_count(c, b);
        let pair_count = count_a.min(count_b) as u32;
        if pair_count > 0 {
            pair_options.push((a, b, ct, elem, atk, pair_count));
        }
    }

    if pair_options.is_empty() {
        return ResolveResult::Skipped;
    }

    // Build choice options — one per valid pair type
    let options: Vec<CardEffect> = pair_options
        .iter()
        .map(|&(_, _, ct, elem, atk, count)| CardEffect::GainAttack {
            amount: atk * count,
            combat_type: ct,
            element: attack_element_to_element(elem),
        })
        .collect();

    if options.len() == 1 {
        // Auto-select: convert crystals + apply attack
        let (a, b, _ct, _elem, _atk, count) = pair_options[0];
        execute_sacrifice_pair(state, player_idx, a, b, count);
        ResolveResult::Decomposed(options)
    } else {
        ResolveResult::NeedsChoiceWith(
            options,
            ChoiceResolution::SacrificePairSelect { pair_options },
        )
    }
}

/// Execute a Sacrifice pair: convert crystals to tokens.
pub(super) fn execute_sacrifice_pair(
    state: &mut GameState,
    player_idx: usize,
    color_a: BasicManaColor,
    color_b: BasicManaColor,
    pair_count: u32,
) {
    let player = &mut state.players[player_idx];
    for _ in 0..pair_count {
        // Remove crystals
        decrement_crystal(&mut player.crystals, color_a);
        decrement_crystal(&mut player.crystals, color_b);
        // Add mana tokens
        player.pure_mana.push(ManaToken {
            color: ManaColor::from(color_a),
            source: ManaTokenSource::Crystal,
            cannot_power_spells: false,
        });
        player.pure_mana.push(ManaToken {
            color: ManaColor::from(color_b),
            source: ManaTokenSource::Crystal,
            cannot_power_spells: false,
        });
    }
}

// =============================================================================
// Cure / Disease resolvers
// =============================================================================

/// Cure: Heal `amount` (healing hand wounds first, adding overflow to `healing_points`,
/// tracking `wounds_healed_from_hand_this_turn`, and firing Golden Grail hooks),
/// draw a card for each Wound healed from hand this turn, and ready each Unit healed this turn.
pub(super) fn resolve_cure(
    state: &mut GameState,
    player_idx: usize,
    amount: u32,
    undo: &mut Option<&mut UndoStack>,
) -> ResolveResult {
    let heal_result = super::atomic::apply_gain_healing(state, player_idx, amount);

    let ready_indices = crate::unit_eligibility::allowed_unit_indices(state, player_idx, |u| {
        u.state == UnitState::Spent
            && state.players[player_idx]
                .units_healed_this_turn
                .contains(&u.instance_id)
    });
    for unit_idx in ready_indices {
        state.players[player_idx].units[unit_idx].state = UnitState::Ready;
    }

    let wounds_healed_this_turn = state.players[player_idx].wounds_healed_from_hand_this_turn;
    if wounds_healed_this_turn > 0 {
        super::atomic::apply_draw_cards(state, player_idx, wounds_healed_this_turn, undo);
    }

    heal_result
}

/// Whether `enemy` is already recorded as blocked or has every attack blocked/reduced
/// to 0 during `CombatPhase::Block` before `record_zeroed_attacks_as_blocked` runs at
/// `EndCombatPhase` (Block -> AssignDamage). Mirrors `record_zeroed_attacks_as_blocked`
/// so zeroed attacks remain declarable for Burning Shield / Shield Bash during Block.
fn is_enemy_blocked_for_disease(
    combat: &CombatState,
    enemy: &CombatEnemy,
    player_id: &mk_types::ids::PlayerId,
    modifiers: &[ActiveModifier],
) -> bool {
    if enemy.is_blocked {
        return true;
    }
    if combat.phase != CombatPhase::Block
        || !crate::combat_resolution::can_attack_player(combat, enemy, player_id, modifiers)
    {
        return false;
    }
    let Some(def) = crate::combat_resolution::enemy_definition(enemy) else {
        return false;
    };
    let num_attacks = mk_data::enemies::attack_count(def);
    if enemy.attacks_blocked.is_empty() || enemy.attacks_blocked.len() != num_attacks {
        return false;
    }
    (0..num_attacks).all(|attack_index| {
        enemy.attacks_blocked[attack_index]
            || (!crate::combat_resolution::attack_is_prevented(enemy, attack_index)
                && crate::combat_resolution::effective_enemy_attack(
                    combat,
                    enemy,
                    def,
                    attack_index,
                    modifiers,
                    player_id,
                )
                .reduced_to_zero)
    })
}

/// Disease: for each fully-blocked non-Volkare, non-Arcane-Immune enemy (including
/// enemies whose attacks are all blocked/zeroed during `CombatPhase::Block`) or blocked
/// opponent unit in PvP, reduce armor to 1 for the rest of combat.
pub(super) fn resolve_disease(state: &mut GameState, player_idx: usize) -> ResolveResult {
    use mk_types::modifier::{
        EnemyStat as ModEnemyStat, ModifierDuration, ModifierEffect,
        ModifierScope, ModifierSource,
    };

    let player_id = state.players[player_idx].id.clone();

    let blocked_enemy_ids: Vec<String> = if state.pvp_combat.is_some() {
        crate::pvp::pvp_disease_eligible_unit_ids(state, player_idx)
            .into_iter()
            .map(|uid| uid.as_str().to_string())
            .collect()
    } else {
        let combat = match state.combat.as_ref() {
            Some(c) => c,
            None => return ResolveResult::Skipped,
        };
        // Find all non-Volkare, non-Arcane-Immune enemies assigned to player
        // where ALL attacks are blocked (or reduced to 0 during Block phase).
        combat
            .enemies
            .iter()
            .filter(|e| {
                !e.is_defeated
                    && !e.is_summoner_hidden
                    && !e.is_volkare()
                    && !crate::combat_resolution::enemy_definition(e).is_some_and(|def| {
                        crate::combat_resolution::has_ability(
                            def,
                            EnemyAbilityType::ArcaneImmunity,
                        )
                    })
                    && crate::combat_resolution::player_faces_enemy(combat, player_id.as_str(), e)
                    && is_enemy_blocked_for_disease(
                        combat,
                        e,
                        &player_id,
                        &state.active_modifiers,
                    )
            })
            .map(|e| e.instance_id.as_str().to_string())
            .collect()
    };

    if blocked_enemy_ids.is_empty() {
        return ResolveResult::Skipped;
    }

    // For each blocked enemy, push a modifier that sets armor to minimum 0 with a
    // large negative change (effectively reducing to 1).
    // We model this as EnemyStat Armor with a very large negative amount and minimum 1.
    for enemy_id in &blocked_enemy_ids {
        crate::modifiers::push_modifier(
            state,
            player_idx,
            "disease_armor",
            ModifierSource::Card {
                card_id: CardId::from(CARD_CURE),
                player_id: player_id.clone(),
            },
            ModifierDuration::Combat,
            ModifierScope::OneEnemy {
                enemy_id: enemy_id.clone(),
            },
            ModifierEffect::EnemyStat {
                stat: ModEnemyStat::Armor,
                amount: -100, // large enough to reduce any armor to minimum
                minimum: 1,
                attack_index: None,
                per_resistance: false,
                fortified_amount: None,
                exclude_resistance: None,
            },
        );
    }

    ResolveResult::Applied
}

// =============================================================================
// SelectCombatEnemy resolver (card-sourced)
// =============================================================================

/// Resolve a SelectCombatEnemy effect from a card.
/// Filters eligible enemies (or PvP opponent units), auto-resolves if 0 or 1, or signals pending if N.
pub(super) fn resolve_select_combat_enemy(
    state: &mut GameState,
    player_idx: usize,
    template: &mk_types::pending::SelectEnemyTemplate,
    source_card_id: Option<&CardId>,
    undo: &mut Option<&mut crate::undo::UndoStack>,
) -> ResolveResult {
    if state.pvp_combat.is_some() {
        let eligible_ids = crate::pvp::pvp_select_enemy_eligible_ids(
            state,
            player_idx,
            template,
            source_card_id.map(CardId::as_str),
            None,
        );
        return match eligible_ids.len() {
            0 => ResolveResult::Skipped,
            1 => {
                if crate::pvp::apply_pvp_select_enemy_effects(
                    state,
                    player_idx,
                    &None,
                    source_card_id,
                    None,
                    &eligible_ids[0],
                    template,
                )
                .is_err()
                {
                    ResolveResult::Skipped
                } else if state.players[player_idx].pending.has_active() {
                    ResolveResult::PendingSet
                } else {
                    ResolveResult::Applied
                }
            }
            _ => ResolveResult::NeedsSelectCombatEnemy {
                card_id: source_card_id.cloned(),
                eligible_enemy_ids: eligible_ids,
                template: *template,
            },
        };
    }

    let combat = match state.combat.as_ref() {
        Some(c) => c,
        None => return ResolveResult::Skipped,
    };

    let eligible_ids =
        crate::select_enemy::select_enemy_eligible_ids(state, player_idx, combat, template);

    match eligible_ids.len() {
        0 => {
            // No eligible enemies — effect fizzles
            ResolveResult::Skipped
        }
        1 => {
            // Auto-resolve with the single eligible enemy
            let uid: Option<mk_types::ids::UnitInstanceId> = None;
            if crate::select_enemy::apply_select_enemy_effects_with_card(
                state,
                player_idx,
                &uid,
                source_card_id,
                &eligible_ids[0],
                template,
                undo.as_deref_mut(),
            )
            .is_err()
            {
                return ResolveResult::Skipped;
            }
            if state.players[player_idx].pending.has_active() {
                ResolveResult::PendingSet
            } else {
                ResolveResult::Applied
            }
        }
        _ => {
            // Multiple eligible — need player to choose
            ResolveResult::NeedsSelectCombatEnemy {
                card_id: source_card_id.cloned(),
                eligible_enemy_ids: eligible_ids,
                template: *template,
            }
        }
    }
}

// =============================================================================
// Spell resolvers (Batch 3)
// =============================================================================

/// Mana Meltdown basic: each active rival loses 1 random crystal (weighted by token count)
/// or takes 1 Wound if they have 0 crystals; caster may gain 1 crystal lost this way
/// (auto-gained when only 1 distinct color was lost; prompted `[lost..., Skip]` when 2+).
/// Mana Radiance powered: choose any basic color; every active player (including caster)
/// takes 1 Wound per crystal of that color owned before gain, then caster gains 2 crystals.
pub(super) fn apply_mana_meltdown(
    state: &mut GameState,
    player_idx: usize,
    powered: bool,
    undo: &mut Option<&mut UndoStack>,
) -> ResolveResult {
    if !powered {
        if crate::end_turn::active_player_count(state) <= 1 {
            return ResolveResult::Skipped;
        }
        let rival_indices = active_rival_indices_in_turn_order(state, player_idx);
        if rival_indices.is_empty() {
            return ResolveResult::Skipped;
        }

        let mut lost_flags = [false; 4];
        for opp_idx in rival_indices {
            let mut tokens = Vec::new();
            for color in ALL_BASIC_MANA_COLORS {
                let count = crystal_count(&state.players[opp_idx].crystals, color);
                for _ in 0..count {
                    tokens.push(color);
                }
            }
            if tokens.is_empty() {
                super::apply_non_enemy_spell_wound(state, opp_idx, 1, true, undo.as_deref_mut());
                continue;
            }
            let first = tokens[0];
            let lost_color = if tokens.iter().all(|&c| c == first) {
                first
            } else {
                let picked_idx = state
                    .rng
                    .random_index(tokens.len())
                    .expect("non-empty crystal token list has valid random index");
                if let Some(stack) = undo.as_mut() {
                    stack.set_checkpoint();
                }
                tokens[picked_idx]
            };
            decrement_crystal(&mut state.players[opp_idx].crystals, lost_color);
            if let Some(slot) = ALL_BASIC_MANA_COLORS.iter().position(|&c| c == lost_color) {
                lost_flags[slot] = true;
            }
        }

        let lost_colors: Vec<BasicManaColor> = ALL_BASIC_MANA_COLORS
            .into_iter()
            .zip(lost_flags)
            .filter_map(|(color, lost)| lost.then_some(color))
            .collect();

        return match lost_colors.len() {
            0 => ResolveResult::Applied,
            1 => {
                gain_crystal_color(state, player_idx, lost_colors[0]);
                ResolveResult::Applied
            }
            _ => {
                let options = vec![CardEffect::Noop; lost_colors.len() + 1];
                ResolveResult::NeedsChoiceWith(
                    options,
                    ChoiceResolution::ManaMeltdownGainCrystal {
                        lost_colors,
                        optional: true,
                    },
                )
            }
        };
    }

    // Powered (Mana Radiance): always offer all 4 basic mana colors regardless of ownership.
    let available_colors = ALL_BASIC_MANA_COLORS.to_vec();
    resolve_eligible_noop_choice(
        available_colors,
        |color| {
            resolve_mana_radiance(state, player_idx, color, undo.as_deref_mut());
            ResolveResult::Applied
        },
        |available_colors| ChoiceResolution::ManaMeltdownColorSelect { available_colors },
    )
}

/// Execute Mana Radiance: every active player (including caster and teammates) takes
/// wounds equal to their crystals of `color` owned before the caster gains 2 crystals
/// of `color` (overflowing to mana tokens at cap 3).
pub(super) fn resolve_mana_radiance(
    state: &mut GameState,
    player_idx: usize,
    color: BasicManaColor,
    mut undo: Option<&mut UndoStack>,
) {
    let mut active_indices = Vec::with_capacity(state.players.len());
    if !state.players[player_idx].flags.contains(PlayerFlags::ELIMINATED) {
        active_indices.push(player_idx);
    }
    active_indices.extend(active_rival_indices_in_turn_order(state, player_idx));
    let wound_counts: Vec<(usize, u32)> = active_indices
        .into_iter()
        .map(|idx| (idx, u32::from(crystal_count(&state.players[idx].crystals, color))))
        .collect();
    for (idx, count) in wound_counts {
        if count > 0 {
            super::apply_non_enemy_spell_wound(state, idx, count, true, undo.as_deref_mut());
        }
    }
    gain_crystal_color(state, player_idx, color);
    gain_crystal_color(state, player_idx, color);
}

/// Mind Read / Mind Steal: choose a basic mana color (all 4 always offered;
/// crystals at cap 3 overflow to mana tokens per Rulebook p.6).
///
/// In multiplayer, each other active player in cyclic turn order discards a
/// matching-color Spell or Action card from hand (auto-discarding when only 1
/// distinct `CardId` matches) or emits `GameEvent::HandRevealed` when holding none.
/// When `powered` (Mind Steal), the caster may permanently steal one discarded
/// Action card (never a Spell) into hand.
pub(super) fn apply_mind_read(
    _state: &mut GameState,
    _player_idx: usize,
    powered: bool,
) -> ResolveResult {
    let eligible_colors = ALL_BASIC_MANA_COLORS.to_vec();
    let options = vec![CardEffect::Noop; eligible_colors.len()];
    ResolveResult::NeedsChoiceWith(
        options,
        ChoiceResolution::MindReadColorSelect {
            eligible_colors,
            powered,
        },
    )
}

fn active_rival_indices_after(state: &GameState, caster_idx: usize) -> Vec<usize> {
    let caster_id = &state.players[caster_idx].id;
    let len = state.turn_order.len();
    let Some(start_pos) = state.turn_order.iter().position(|id| id == caster_id) else {
        return Vec::new();
    };
    let mut rivals = Vec::new();
    for offset in 1..len {
        let id = &state.turn_order[(start_pos + offset) % len];
        if let Some(rival_idx) = state.players.iter().position(|p| p.id == *id) {
            if rival_idx != caster_idx
                && !state.players[rival_idx]
                    .flags
                    .contains(PlayerFlags::ELIMINATED)
            {
                rivals.push(rival_idx);
            }
        }
    }
    rivals
}

struct MindReadContext {
    caster_idx: usize,
    color: BasicManaColor,
    powered: bool,
    remaining_rival_indices: Vec<usize>,
    discarded_action_cards: Vec<(usize, CardId)>,
    caster_source_card_id: Option<CardId>,
    caster_continuation: Vec<mk_types::pending::ContinuationEntry>,
}

fn advance_mind_read_rivals(
    state: &mut GameState,
    mut ctx: MindReadContext,
    undo: Option<&mut UndoStack>,
) {
    while !ctx.remaining_rival_indices.is_empty() {
        let rival_idx = ctx.remaining_rival_indices.remove(0);
        let matching = super::card_queries::eligible_hand_card_indices(
            &state.players[rival_idx].hand,
            |card_id| super::card_queries::is_spell_or_action_of_color(card_id, ctx.color),
        );

        if matching.is_empty() {
            let player_id = state.players[rival_idx].id.clone();
            let cards = state.players[rival_idx].hand.clone();
            state
                .event_buffer
                .push(mk_types::events::GameEvent::HandRevealed { player_id, cards });
            continue;
        }

        let first_card = &state.players[rival_idx].hand[matching[0]];
        let has_multiple_distinct = matching
            .iter()
            .any(|&idx| &state.players[rival_idx].hand[idx] != first_card);

        if !has_multiple_distinct {
            let card_id = state.players[rival_idx].hand.remove(matching[0]);
            state.players[rival_idx].discard.push(card_id.clone());
            let public_source = crate::public_choice_event::public_card_source(
                state,
                ctx.caster_source_card_id.as_ref(),
            );
            let card_label = crate::choice_description::card_display_name(&card_id);
            state
                .event_buffer
                .push(mk_types::events::GameEvent::ChoiceResolved {
                    player_id: state.players[rival_idx].id.clone(),
                    choice_index: 0,
                    card_id: public_source,
                    skill_id: None,
                    chosen_description: Some(format!("Discard {card_label}")),
                });
            if ctx.powered && super::card_queries::is_action_card(&card_id) {
                ctx.discarded_action_cards.push((rival_idx, card_id));
            }
            continue;
        }

        let option_count = matching.len();
        state.players[rival_idx].pending.stash_turn_start_pending();
        state.players[rival_idx].pending.active = Some(ActivePending::Choice(PendingChoice {
            card_id: ctx.caster_source_card_id.clone(),
            skill_id: None,
            unit_instance_id: None,
            options: vec![CardEffect::Noop; option_count],
            continuation: Vec::new(),
            movement_bonus_applied: false,
            resolution: ChoiceResolution::MindReadRivalDiscard {
                caster_idx: ctx.caster_idx,
                color: ctx.color,
                powered: ctx.powered,
                eligible_hand_indices: matching,
                remaining_rival_indices: ctx.remaining_rival_indices,
                discarded_action_cards: ctx.discarded_action_cards,
                caster_source_card_id: ctx.caster_source_card_id,
                caster_continuation: ctx.caster_continuation,
            },
        }));
        return;
    }

    if ctx.powered && !ctx.discarded_action_cards.is_empty() {
        let option_count = 1 + ctx.discarded_action_cards.len();
        state.players[ctx.caster_idx].pending.active =
            Some(ActivePending::Choice(PendingChoice {
                card_id: ctx.caster_source_card_id,
                skill_id: None,
                unit_instance_id: None,
                options: vec![CardEffect::Noop; option_count],
                continuation: ctx.caster_continuation,
                movement_bonus_applied: false,
                resolution: ChoiceResolution::MindStealSelect {
                    discarded_action_cards: ctx.discarded_action_cards,
                },
            }));
    } else {
        resume_continuation(
            state,
            ctx.caster_idx,
            ctx.caster_source_card_id,
            ctx.caster_continuation,
            undo,
        );
        super::choice_resolution::restore_choice_interrupted_turn_start_pending(
            state,
            ctx.caster_idx,
        );
    }
}

pub(super) fn resolve_mind_read_color_choice(
    state: &mut GameState,
    caster_idx: usize,
    choice_index: usize,
    eligible_colors: &[BasicManaColor],
    powered: bool,
    choice: PendingChoice,
    mut undo: Option<&mut UndoStack>,
) -> Result<(), ResolveChoiceError> {
    let Some(&color) = eligible_colors.get(choice_index) else {
        state.players[caster_idx].pending.active = Some(ActivePending::Choice(choice));
        return Err(ResolveChoiceError::InvalidChoiceIndex);
    };

    apply_gain_crystal_color(state, caster_idx, color);

    let remaining_rival_indices = active_rival_indices_after(state, caster_idx);
    if !remaining_rival_indices.is_empty() {
        if let Some(u) = undo.as_deref_mut() {
            u.set_checkpoint();
        }
    }

    advance_mind_read_rivals(
        state,
        MindReadContext {
            caster_idx,
            color,
            powered,
            remaining_rival_indices,
            discarded_action_cards: Vec::new(),
            caster_source_card_id: choice.card_id,
            caster_continuation: choice.continuation,
        },
        undo,
    );
    Ok(())
}

pub(super) fn resolve_mind_read_rival_discard_choice(
    state: &mut GameState,
    rival_idx: usize,
    choice_index: usize,
    choice: PendingChoice,
    undo: Option<&mut UndoStack>,
) -> Result<(), ResolveChoiceError> {
    let ChoiceResolution::MindReadRivalDiscard {
        caster_idx,
        color,
        powered,
        eligible_hand_indices,
        remaining_rival_indices,
        mut discarded_action_cards,
        caster_source_card_id,
        caster_continuation,
    } = choice.resolution.clone()
    else {
        state.players[rival_idx].pending.active = Some(ActivePending::Choice(choice));
        return Err(ResolveChoiceError::InternalError(
            "expected MindReadRivalDiscard resolution".into(),
        ));
    };

    let Some(&hand_idx) = eligible_hand_indices.get(choice_index) else {
        state.players[rival_idx].pending.active = Some(ActivePending::Choice(choice));
        return Err(ResolveChoiceError::InvalidChoiceIndex);
    };
    let Some(card) = state.players[rival_idx].hand.get(hand_idx) else {
        state.players[rival_idx].pending.active = Some(ActivePending::Choice(choice));
        return Err(ResolveChoiceError::InternalError(
            "MindReadRivalDiscard hand index out of bounds".into(),
        ));
    };
    if !super::card_queries::is_spell_or_action_of_color(card, color) {
        state.players[rival_idx].pending.active = Some(ActivePending::Choice(choice));
        return Err(ResolveChoiceError::InternalError(
            "MindReadRivalDiscard hand index no longer matches required color".into(),
        ));
    }

    let card_id = state.players[rival_idx].hand.remove(hand_idx);
    state.players[rival_idx].discard.push(card_id.clone());
    if powered && super::card_queries::is_action_card(&card_id) {
        discarded_action_cards.push((rival_idx, card_id));
    }

    super::choice_resolution::restore_choice_interrupted_turn_start_pending(state, rival_idx);

    advance_mind_read_rivals(
        state,
        MindReadContext {
            caster_idx,
            color,
            powered,
            remaining_rival_indices,
            discarded_action_cards,
            caster_source_card_id,
            caster_continuation,
        },
        undo,
    );
    Ok(())
}

pub(super) fn resolve_mind_steal_select_choice(
    state: &mut GameState,
    caster_idx: usize,
    choice_index: usize,
    discarded_action_cards: &[(usize, CardId)],
    choice: PendingChoice,
    undo: Option<&mut UndoStack>,
) -> Result<(), ResolveChoiceError> {
    if choice_index > discarded_action_cards.len() {
        state.players[caster_idx].pending.active = Some(ActivePending::Choice(choice));
        return Err(ResolveChoiceError::InvalidChoiceIndex);
    }

    if choice_index > 0 {
        let (source_rival_idx, card_id) = &discarded_action_cards[choice_index - 1];
        if let Some(pos) = state.players[*source_rival_idx]
            .discard
            .iter()
            .rposition(|c| c == card_id)
        {
            let stolen = state.players[*source_rival_idx].discard.remove(pos);
            state.players[caster_idx].hand.push(stolen);
        }
    }

    resume_continuation(
        state,
        caster_idx,
        choice.card_id,
        choice.continuation,
        undo,
    );
    super::choice_resolution::restore_choice_interrupted_turn_start_pending(state, caster_idx);
    Ok(())
}

/// Free Recruit (Call to Glory / Banner of Command powered): recruit any unit from offer for free.
/// If at Command limit, first prompt the player to disband an eligible non-Bonds unit whose
/// removal actually opens a command slot.
pub(super) fn apply_free_recruit(
    state: &mut GameState,
    player_idx: usize,
) -> ResolveResult {
    let player = &state.players[player_idx];
    let command_slots = crate::commerce::player_command_slots(player);
    let has_room = player.units.len() < command_slots;
    if !has_room {
        if free_recruit_unit_indices(&state.offers.units, true).is_empty() {
            return ResolveResult::Skipped;
        }
        let disbandable = crate::commerce::disbandable_unit_indices_for_free_recruit(player);
        if disbandable.is_empty() {
            return ResolveResult::Skipped;
        }
        let options = vec![CardEffect::Noop; disbandable.len()];
        return ResolveResult::NeedsChoiceWith(
            options,
            ChoiceResolution::FreeRecruitDisband {
                eligible_unit_indices: disbandable,
            },
        );
    }

    let eligible_indices = free_recruit_unit_indices(&state.offers.units, true);
    resolve_eligible_noop_choice(
        eligible_indices,
        |offer_index| {
            execute_free_recruit(state, player_idx, offer_index);
            ResolveResult::Applied
        },
        |eligible_unit_indices| ChoiceResolution::FreeRecruitTarget { eligible_unit_indices },
    )
}

/// Execute free recruit: add unit to player and remove from offer.
/// Unit offer is NOT replenished mid-round (rulebook Gain Effects 3b);
/// it is replenished at the start of the next Round.
pub(super) fn execute_free_recruit(
    state: &mut GameState,
    player_idx: usize,
    offer_index: usize,
) {
    let unit_id = crate::volkare::remove_unit_offer_at(state, offer_index);
    let unit_def = mk_data::units::get_unit(unit_id.as_str());
    let instance_id = mk_types::ids::UnitInstanceId::from(
        format!("unit_{}", state.next_instance_counter).as_str(),
    );
    state.next_instance_counter += 1;
    let inst_id = instance_id.clone();
    state.players[player_idx].units.push(mk_types::state::PlayerUnit {
        unit_id: unit_id.clone(),
        instance_id,
        level: unit_def.map_or(1, |d| d.level),
        state: UnitState::Ready,
        wounded: false,
        poisoned: false,
        used_resistance_this_combat: false,
        used_ability_indices: Vec::new(),
        mana_token: None,
    });
    state.players[player_idx]
        .units_recruited_this_turn
        .push(inst_id.clone());
    crate::commerce::maybe_bind_overflow_to_bonds_slot(&mut state.players[player_idx], inst_id);
    state.players[player_idx]
        .flags
        .insert(PlayerFlags::HAS_TAKEN_ACTION_THIS_TURN);
    // FreeRecruit triggers RecruitmentBonus (e.g. Heroic Tale) without setting
    // HAS_RECRUITED_UNIT_THIS_TURN so On Her Own ("recruit no Unit for Influence") stays intact.
    crate::action_pipeline::apply_recruitment_bonuses(state, player_idx);
}

#[derive(Clone, Copy)]
struct SkipEnemyAttackConfig {
    source_card_id: &'static str,
    modifier_id: &'static str,
    max_targets: Option<u32>,
    scale_move_cost: bool,
}

const WINGS_OF_NIGHT_CONFIG: SkipEnemyAttackConfig = SkipEnemyAttackConfig {
    source_card_id: CARD_WINGS_OF_WIND,
    modifier_id: "wings_night",
    max_targets: None,
    scale_move_cost: true,
};

const BANNER_OF_FEAR_MAX_TARGETS: u32 = 3;

const BANNER_OF_FEAR_CONFIG: SkipEnemyAttackConfig = SkipEnemyAttackConfig {
    source_card_id: CARD_BANNER_OF_FEAR,
    modifier_id: "banner_fear_powered",
    max_targets: Some(BANNER_OF_FEAR_MAX_TARGETS),
    scale_move_cost: false,
};

/// Return true if every attack of `enemy` is already prevented (blocked or cancelled).
fn enemy_all_attacks_prevented(enemy: &CombatEnemy) -> bool {
    let Some(def) = crate::combat_resolution::enemy_definition(enemy) else {
        return false;
    };
    let count = mk_data::enemies::attack_count(def);
    count == 0
        || (0..count).all(|idx| crate::combat_resolution::attack_is_prevented(enemy, idx))
}

/// Find active, visible, non-arcane-immune enemies assigned to `player_idx`
/// (or non-prevented contributing opponent units in PvP `Block`) whose attacks
/// have not already been skipped or cancelled/blocked.
pub(crate) fn skip_enemy_attack_eligible_enemies(
    state: &GameState,
    player_idx: usize,
) -> Vec<String> {
    if state.pvp_combat.is_some() {
        return crate::pvp::pvp_preventable_contributing_unit_ids(state, player_idx);
    }
    let Some(combat) = state.combat.as_ref() else {
        return Vec::new();
    };
    let player_id = &state.players[player_idx].id;

    combat
        .enemies
        .iter()
        .filter(|e| {
            is_spell_targetable_enemy(e)
                && crate::combat_resolution::can_attack_player(
                    combat,
                    e,
                    player_id,
                    &state.active_modifiers,
                )
                && !enemy_all_attacks_prevented(e)
        })
        .map(|e| e.instance_id.to_string())
        .collect()
}

/// Wings of Night: iterative enemy targeting (skip attack for scaling move cost).
pub(super) fn apply_wings_of_night(state: &mut GameState, player_idx: usize) -> ResolveResult {
    resolve_skip_enemy_attack_step(state, player_idx, 0, WINGS_OF_NIGHT_CONFIG)
}

/// Banner of Fear (powered): iterative enemy targeting (skip up to 3 attacks, 0 move cost).
pub(super) fn apply_banner_of_fear_powered(
    state: &mut GameState,
    player_idx: usize,
) -> ResolveResult {
    resolve_skip_enemy_attack_step(state, player_idx, 0, BANNER_OF_FEAR_CONFIG)
}

/// Shared iterative step for Wings of Night and Banner of Fear (powered).
fn resolve_skip_enemy_attack_step(
    state: &mut GameState,
    player_idx: usize,
    targets_so_far: u32,
    config: SkipEnemyAttackConfig,
) -> ResolveResult {
    if state.combat.is_none() && state.pvp_combat.is_none() {
        return ResolveResult::Skipped;
    }

    if config.max_targets.is_some_and(|max| targets_so_far >= max) {
        return ResolveResult::Applied;
    }

    // Move cost for the next target: 0, 1, 2, 3, ... when `scale_move_cost` is set.
    if config.scale_move_cost
        && targets_so_far > 0
        && state.players[player_idx].move_points < targets_so_far
    {
        return ResolveResult::Applied;
    }

    let eligible_enemy_ids = skip_enemy_attack_eligible_enemies(state, player_idx);

    if eligible_enemy_ids.is_empty() {
        return ResolveResult::Applied;
    }

    // Build options: "Done" (if targets_so_far > 0) + one per eligible enemy.
    let mut options =
        Vec::with_capacity(eligible_enemy_ids.len() + usize::from(targets_so_far > 0));
    if targets_so_far > 0 {
        options.push(CardEffect::Noop); // "Done"
    }
    options.resize(options.len() + eligible_enemy_ids.len(), CardEffect::Noop);

    let resolution = if let Some(max_targets) = config.max_targets {
        ChoiceResolution::BannerOfFearTarget {
            eligible_enemy_ids,
            targets_so_far,
            max_targets,
        }
    } else {
        ChoiceResolution::WingsOfNightTarget {
            eligible_enemy_ids,
            targets_so_far,
        }
    };

    ResolveResult::NeedsChoiceWith(options, resolution)
}

/// Resume a saved Wings of Night target selection (or "Done").
/// Returns `Ok(None)` when handled, or `Ok(Some(choice))` to fall through to
/// `choice_resolution`'s default chosen-effect drain on synthetic indices.
pub(super) fn resolve_wings_of_night_choice(
    state: &mut GameState,
    player_idx: usize,
    choice_index: usize,
    choice: PendingChoice,
    undo: Option<&mut UndoStack>,
) -> Result<Option<PendingChoice>, ResolveChoiceError> {
    if !matches!(choice.resolution, ChoiceResolution::WingsOfNightTarget { .. }) {
        return Err(ResolveChoiceError::InternalError(
            "unexpected Wings of Night choice".to_string(),
        ));
    }
    resolve_skip_enemy_attack_choice(state, player_idx, choice_index, choice, undo)
}

/// Resume a saved Banner of Fear (powered) target selection (or "Done").
/// Returns `Ok(None)` when handled, or `Ok(Some(choice))` to fall through to
/// `choice_resolution`'s default chosen-effect drain on synthetic indices.
pub(super) fn resolve_banner_of_fear_choice(
    state: &mut GameState,
    player_idx: usize,
    choice_index: usize,
    choice: PendingChoice,
    undo: Option<&mut UndoStack>,
) -> Result<Option<PendingChoice>, ResolveChoiceError> {
    if !matches!(choice.resolution, ChoiceResolution::BannerOfFearTarget { .. }) {
        return Err(ResolveChoiceError::InternalError(
            "unexpected Banner of Fear choice".to_string(),
        ));
    }
    resolve_skip_enemy_attack_choice(state, player_idx, choice_index, choice, undo)
}

fn resolve_skip_enemy_attack_choice(
    state: &mut GameState,
    player_idx: usize,
    choice_index: usize,
    choice: PendingChoice,
    undo: Option<&mut UndoStack>,
) -> Result<Option<PendingChoice>, ResolveChoiceError> {
    let (eligible_enemy_ids, targets_so_far, config) = match &choice.resolution {
        ChoiceResolution::WingsOfNightTarget {
            eligible_enemy_ids,
            targets_so_far,
        } => (eligible_enemy_ids, *targets_so_far, WINGS_OF_NIGHT_CONFIG),
        ChoiceResolution::BannerOfFearTarget {
            eligible_enemy_ids,
            targets_so_far,
            max_targets,
        } => (
            eligible_enemy_ids,
            *targets_so_far,
            SkipEnemyAttackConfig {
                max_targets: Some(*max_targets),
                ..BANNER_OF_FEAR_CONFIG
            },
        ),
        _ => {
            return Err(ResolveChoiceError::InternalError(
                "unexpected skip-enemy-attack choice".to_string(),
            ));
        }
    };

    // Check if "Done" was selected (index 0 when targets_so_far > 0).
    let done_offset = usize::from(targets_so_far > 0);
    if targets_so_far > 0 && choice_index == 0 {
        resume_continuation(state, player_idx, choice.card_id, choice.continuation, undo);
        return Ok(None);
    }
    let enemy_idx = choice_index - done_offset;
    let Some(enemy_id) = eligible_enemy_ids.get(enemy_idx).cloned() else {
        return Ok(Some(choice));
    };

    let source_card_id = choice.card_id;
    // Deduct scaling move cost when applicable.
    if config.scale_move_cost && targets_so_far > 0 {
        state.players[player_idx].move_points = state.players[player_idx]
            .move_points
            .saturating_sub(targets_so_far);
    }
    // Apply skip attack (PvP deducts contributing unit; PvE pushes EnemySkipAttack modifier).
    if state.pvp_combat.is_some() {
        crate::pvp::deduct_pvp_unit_contribution(
            state,
            &mk_types::ids::UnitInstanceId::from(enemy_id.as_str()),
        );
    } else {
        let player_id = state.players[player_idx].id.clone();
        crate::modifiers::push_modifier(
            state,
            player_idx,
            config.modifier_id,
            ModifierSource::Card {
                card_id: CardId::from(config.source_card_id),
                player_id,
            },
            ModifierDuration::Combat,
            ModifierScope::OneEnemy { enemy_id },
            ModifierEffect::EnemySkipAttack,
        );
    }
    // Continue to next target if under max_targets and eligible targets remain.
    let next_targets = targets_so_far + 1;
    match resolve_skip_enemy_attack_step(state, player_idx, next_targets, config) {
        ResolveResult::NeedsChoiceWith(options, resolution) => {
            state.players[player_idx].pending.active =
                Some(ActivePending::Choice(PendingChoice {
                    card_id: source_card_id,
                    skill_id: None,
                    unit_instance_id: None,
                    options,
                    continuation: choice.continuation,
                    movement_bonus_applied: false,
                    resolution,
                }));
        }
        _ => {
            resume_continuation(
                state,
                player_idx,
                source_card_id,
                choice.continuation,
                undo,
            );
        }
    }
    Ok(None)
}

/// Possess Enemy: target enemy (or contributing opponent unit in PvP `Block`) → skip attack + gain melee attack.
pub(super) fn apply_possess_enemy(state: &mut GameState, player_idx: usize) -> ResolveResult {
    let eligible_enemy_ids: Vec<String> = if state.pvp_combat.is_some() {
        crate::pvp::pvp_preventable_contributing_unit_ids(state, player_idx)
    } else {
        let combat = match state.combat.as_ref() {
            Some(c) => c,
            None => return ResolveResult::Skipped,
        };

        let player_id = state.players[player_idx].id.as_str();
        combat
            .enemies
            .iter()
            .filter(|e| {
                is_spell_targetable_enemy(e)
                    && crate::combat_resolution::player_faces_enemy(combat, player_id, e)
            })
            .map(|e| e.instance_id.to_string())
            .collect()
    };

    resolve_eligible_noop_choice(
        eligible_enemy_ids,
        |enemy_id| {
            execute_possess_enemy(state, player_idx, &enemy_id);
            ResolveResult::Applied
        },
        |eligible_enemy_ids| ChoiceResolution::PossessEnemyTarget { eligible_enemy_ids },
    )
}

const MOD_POSSESS_SKIP: &str = "possess_skip";
const MOD_POSSESS_ATTACK: &str = "possess_attack";
const MOD_POSSESS_PENDING: &str = "possess_pending";

/// Sum all attack components (including city defender bonuses, ignoring special abilities)
/// for a possessed enemy into `ElementalValues`. Zero-damage attacks (e.g. Summoners) do
/// not receive city attack bonuses.
fn compute_possess_attack_elements(combat: &CombatState, enemy: &CombatEnemy) -> ElementalValues {
    let Some(def) = crate::combat_resolution::enemy_definition(enemy) else {
        return ElementalValues::default();
    };
    let city_colors = crate::combat_resolution::effective_city_colors_for_enemy(combat, enemy);
    let mut totals = ElementalValues::default();
    for idx in 0..mk_data::enemies::attack_count(def) {
        let (raw_damage, _, _) = crate::combat_resolution::get_enemy_attack_info(def, idx);
        if raw_damage == 0 {
            continue;
        }
        let (damage, element, _) =
            crate::combat_resolution::get_enemy_attack_info_with_cities(def, idx, city_colors);
        crate::combat::add_to_elemental(&mut totals, element, damage);
    }
    totals
}

fn first_non_zero_element(ev: ElementalValues) -> Element {
    if ev.physical > 0 {
        Element::Physical
    } else if ev.fire > 0 {
        Element::Fire
    } else if ev.ice > 0 {
        Element::Ice
    } else if ev.cold_fire > 0 {
        Element::ColdFire
    } else {
        Element::Physical
    }
}

/// Map a possessed enemy to the instance ID excluded in Attack-phase targeting.
///
/// Summoned monsters are removed at `AssignDamage -> Attack` while their parent
/// Summoner returns; walking `summoned_by_instance_id` to the root Summoner keeps
/// the restriction bound to the returning Summoner instead of a deleted summon ID.
fn possess_restriction_enemy_id(combat: Option<&CombatState>, enemy_id: &str) -> String {
    let Some(combat) = combat else {
        return enemy_id.to_string();
    };
    let mut current_id = enemy_id;
    for _ in 0..combat.enemies.len() {
        let Some(parent_id) = combat
            .enemies
            .iter()
            .find(|e| e.instance_id.as_str() == current_id)
            .and_then(|e| e.summoned_by_instance_id.as_ref().map(CombatInstanceId::as_str))
        else {
            break;
        };
        current_id = parent_id;
    }
    current_id.to_string()
}

fn grant_possess_attack_now(
    state: &mut GameState,
    player_idx: usize,
    enemy_id: &str,
    raw_elements: ElementalValues,
    record_overload: bool,
    deferred_overload_bonus: u32,
) {
    let player_id = state.players[player_idx].id.clone();
    let also_siege = crate::combat::has_add_siege_to_attacks(state, player_idx);
    let mut effective_elements = ElementalValues::default();
    for (element, amount) in [
        (Element::Physical, raw_elements.physical),
        (Element::Fire, raw_elements.fire),
        (Element::Ice, raw_elements.ice),
        (Element::ColdFire, raw_elements.cold_fire),
    ] {
        if amount == 0 {
            continue;
        }
        let effective_element = if record_overload {
            // Route through apply_card_bonused_attack so attack modifiers and Mana Overload tracking apply.
            super::atomic::apply_card_bonused_attack(
                state,
                player_idx,
                amount,
                CombatType::Melee,
                element,
                None,
            )
        } else {
            crate::combat::apply_attack_with_modifiers(
                state,
                player_idx,
                amount,
                CombatType::Melee,
                element,
            )
        };
        crate::combat::add_to_elemental(&mut effective_elements, effective_element, amount);
    }

    let total = effective_elements.total();
    if total > 0 {
        let primary_element = first_non_zero_element(effective_elements);
        if !record_overload && deferred_overload_bonus > 0 {
            crate::combat::apply_attack_with_modifiers(
                state,
                player_idx,
                deferred_overload_bonus,
                CombatType::Melee,
                primary_element,
            );
        }
        let restricted_enemy_id = possess_restriction_enemy_id(state.combat.as_deref(), enemy_id);
        crate::modifiers::push_modifier(
            state,
            player_idx,
            MOD_POSSESS_ATTACK,
            ModifierSource::Card {
                card_id: CardId::from(CARD_CHARM),
                player_id,
            },
            ModifierDuration::Combat,
            ModifierScope::SelfScope,
            ModifierEffect::PossessAttackRestriction {
                possessed_enemy_id: restricted_enemy_id,
                attack_amount: total,
                element: primary_element,
                elements: Some(effective_elements),
                also_siege,
            },
        );
    }
}

/// Apply all deferred *Possess* Attack-phase grants whose possessed enemy is still alive.
pub(crate) fn apply_pending_possess_attacks(state: &mut GameState) {
    let mut pending = Vec::new();
    let mut kept = Vec::with_capacity(state.active_modifiers.len());
    for modifier in state.active_modifiers.drain(..) {
        match modifier.effect {
            ModifierEffect::PossessPendingAttack {
                possessed_enemy_id,
                attack_amount,
                element,
                elements,
                mana_overload_bonus,
            } => {
                pending.push((
                    modifier.created_by_player_id,
                    possessed_enemy_id,
                    attack_amount,
                    element,
                    elements,
                    mana_overload_bonus,
                ));
            }
            _ => kept.push(modifier),
        }
    }
    state.active_modifiers = kept;

    for (owner_id, possessed_enemy_id, attack_amount, element, elements, mana_overload_bonus) in
        pending
    {
        let target_alive = state.combat.as_ref().is_some_and(|combat| {
            combat
                .enemies
                .iter()
                .any(|e| e.instance_id.as_str() == possessed_enemy_id && !e.is_defeated)
        });
        if !target_alive {
            continue;
        }
        let Some(owner_idx) = state.players.iter().position(|p| p.id == owner_id) else {
            continue;
        };
        let raw_elements =
            crate::modifiers::possess_restricted_elements(attack_amount, element, elements);
        grant_possess_attack_now(
            state,
            owner_idx,
            &possessed_enemy_id,
            raw_elements,
            false,
            mana_overload_bonus,
        );
    }
}

/// Execute possess: skip attack + grant melee attack = enemy attack(s) (deferred until Attack phase if cast earlier).
pub(super) fn execute_possess_enemy(state: &mut GameState, player_idx: usize, enemy_id: &str) {
    let player_id = state.players[player_idx].id.clone();

    if state.pvp_combat.is_some() {
        let uid = mk_types::ids::UnitInstanceId::from(enemy_id);
        if let Some(mut deducted) = crate::pvp::deduct_pvp_unit_contribution(state, &uid) {
            if deducted.total() > 0 {
                let mana_overload_bonus = state.players[player_idx]
                    .pending
                    .mana_overload
                    .as_ref()
                    .map(|mo| mo.marked_color)
                    .filter(|&color| {
                        crate::skills::skills_interactive::consume_mana_overload_for_player(
                            state,
                            player_idx,
                            color,
                        )
                    })
                    .map_or(0, |_| crate::skills::skills_interactive::MANA_OVERLOAD_BONUS);
                if mana_overload_bonus > 0 {
                    let elem = first_non_zero_element(deducted);
                    crate::combat::add_to_elemental(&mut deducted, elem, mana_overload_bonus);
                }
            }
            if let Some(pvp) = state.pvp_combat.as_deref_mut() {
                let entry = pvp.possessed_attacks.entry(player_id).or_default();
                *entry = crate::combat_resolution::add_elements(entry, &deducted);
            }
        }
        return;
    }

    let raw_elements = state
        .combat
        .as_ref()
        .and_then(|combat| {
            combat
                .enemies
                .iter()
                .find(|e| e.instance_id.as_str() == enemy_id)
                .map(|enemy| compute_possess_attack_elements(combat, enemy))
        })
        .unwrap_or_default();

    // Apply skip attack modifier
    crate::modifiers::push_modifier(
        state,
        player_idx,
        MOD_POSSESS_SKIP,
        ModifierSource::Card {
            card_id: CardId::from(CARD_CHARM),
            player_id: player_id.clone(),
        },
        ModifierDuration::Combat,
        ModifierScope::OneEnemy {
            enemy_id: enemy_id.to_string(),
        },
        ModifierEffect::EnemySkipAttack,
    );

    let phase = state.combat.as_ref().map(|c| c.phase);
    let total = raw_elements.total();
    if phase == Some(CombatPhase::Attack) {
        grant_possess_attack_now(state, player_idx, enemy_id, raw_elements, true, 0);
    } else if phase.is_some() && total > 0 {
        let mana_overload_bonus = state.players[player_idx]
            .pending
            .mana_overload
            .as_ref()
            .map(|mo| mo.marked_color)
            .filter(|&color| {
                crate::skills::skills_interactive::consume_mana_overload_for_player(
                    state,
                    player_idx,
                    color,
                )
            })
            .map_or(0, |_| crate::skills::skills_interactive::MANA_OVERLOAD_BONUS);

        crate::modifiers::push_modifier(
            state,
            player_idx,
            MOD_POSSESS_PENDING,
            ModifierSource::Card {
                card_id: CardId::from(CARD_CHARM),
                player_id,
            },
            ModifierDuration::Combat,
            ModifierScope::SelfScope,
            ModifierEffect::PossessPendingAttack {
                possessed_enemy_id: enemy_id.to_string(),
                attack_amount: total,
                element: first_non_zero_element(raw_elements),
                elements: Some(raw_elements),
                mana_overload_bonus,
            },
        );
    }
}

/// Ready Units Budget: iteratively ready spent units up to total_levels.
pub(super) fn apply_ready_units_budget(
    state: &mut GameState,
    player_idx: usize,
    total_levels: u32,
) -> ResolveResult {
    resolve_ready_units_budget_step(state, player_idx, total_levels)
}

/// Ready Units Budget step: find eligible spent units within remaining budget.
fn resolve_ready_units_budget_step(
    state: &mut GameState,
    player_idx: usize,
    remaining_levels: u32,
) -> ResolveResult {
    let player = &state.players[player_idx];
    let eligible: Vec<usize> = player
        .units
        .iter()
        .enumerate()
        .filter(|(_, u)| {
            u.state == UnitState::Spent
                && (u.level as u32) <= remaining_levels
                && crate::unit_eligibility::is_unit_allowed_by_maze_restriction(
                    state,
                    player_idx,
                    u.instance_id.as_str(),
                )
        })
        .map(|(i, _)| i)
        .collect();

    match eligible.len() {
        0 => ResolveResult::Applied, // No more eligible units
        1 => {
            // Auto-ready the only option
            let unit_level = state.players[player_idx].units[eligible[0]].level as u32;
            state.players[player_idx].units[eligible[0]].state = UnitState::Ready;
            let new_remaining = remaining_levels - unit_level;
            if new_remaining > 0 {
                // Check for more eligible units
                resolve_ready_units_budget_step(state, player_idx, new_remaining)
            } else {
                ResolveResult::Applied
            }
        }
        _ => {
            // Present choice: "Done" + one per eligible unit
            let mut options = vec![CardEffect::Noop]; // "Done"
            for _ in &eligible {
                options.push(CardEffect::Noop);
            }
            ResolveResult::NeedsChoiceWith(
                options,
                ChoiceResolution::ReadyUnitsBudgetSelect {
                    eligible_unit_indices: eligible,
                    remaining_levels,
                },
            )
        }
    }
}

/// Resume a saved Ready Units Budget unit selection (or "Done").
/// Returns `Ok(None)` when handled, or `Ok(Some(choice))` to fall through to
/// `choice_resolution`'s default chosen-effect drain on synthetic indices.
pub(super) fn resolve_ready_units_budget_choice(
    state: &mut GameState,
    player_idx: usize,
    choice_index: usize,
    choice: PendingChoice,
    undo: Option<&mut UndoStack>,
) -> Result<Option<PendingChoice>, ResolveChoiceError> {
    let ChoiceResolution::ReadyUnitsBudgetSelect {
        ref eligible_unit_indices,
        remaining_levels,
    } = choice.resolution
    else {
        return Err(ResolveChoiceError::InternalError(
            "unexpected Ready Units Budget choice".to_string(),
        ));
    };

    if choice_index == 0 {
        // "Done"
        resume_continuation(state, player_idx, choice.card_id, choice.continuation, undo);
        return Ok(None);
    }
    let unit_idx_in_list = choice_index - 1;
    let Some(&unit_idx) = eligible_unit_indices.get(unit_idx_in_list) else {
        return Ok(Some(choice));
    };

    let source_card_id = choice.card_id;
    let unit_level = state.players[player_idx].units[unit_idx].level as u32;
    state.players[player_idx].units[unit_idx].state = UnitState::Ready;
    let new_remaining = remaining_levels - unit_level;
    if new_remaining > 0 {
        match resolve_ready_units_budget_step(state, player_idx, new_remaining) {
            ResolveResult::NeedsChoiceWith(options, resolution) => {
                state.players[player_idx].pending.active =
                    Some(ActivePending::Choice(PendingChoice {
                        card_id: source_card_id,
                        skill_id: None,
                        unit_instance_id: None,
                        options,
                        continuation: choice.continuation,
                        movement_bonus_applied: false,
                        resolution,
                    }));
            }
            _ => {
                resume_continuation(
                    state,
                    player_idx,
                    source_card_id,
                    choice.continuation,
                    undo,
                );
            }
        }
    } else {
        resume_continuation(state, player_idx, source_card_id, choice.continuation, undo);
    }
    Ok(None)
}

/// Ready Units for Influence: iteratively ready spent units up to `max_level`
/// by paying `cost_per_level * unit.level` Influence each.
pub(super) fn apply_ready_units_for_influence(
    state: &mut GameState,
    player_idx: usize,
    max_level: u8,
    cost_per_level: u32,
) -> ResolveResult {
    resolve_ready_units_for_influence_step(state, player_idx, max_level, cost_per_level)
}

/// Ready Units for Influence step: always offers "Done" at index 0 even when only
/// one spent unit is eligible, because readying costs Influence the player may wish to keep.
fn resolve_ready_units_for_influence_step(
    state: &GameState,
    player_idx: usize,
    max_level: u8,
    cost_per_level: u32,
) -> ResolveResult {
    let eligible = crate::unit_eligibility::eligible_spent_unit_indices_for_influence(
        state,
        player_idx,
        max_level,
        cost_per_level,
    );

    if eligible.is_empty() {
        return ResolveResult::Applied;
    }

    // Index 0 is always "Done"; indices 1..=eligible.len() correspond to eligible units.
    let options = vec![CardEffect::Noop; eligible.len() + 1];
    ResolveResult::NeedsChoiceWith(
        options,
        ChoiceResolution::ReadyUnitsForInfluenceSelect {
            eligible_unit_indices: eligible,
            max_level,
            cost_per_level,
        },
    )
}

/// Resume a saved Ready Units for Influence unit selection (or "Done").
/// Returns `Ok(None)` when handled, or `Ok(Some(choice))` to fall through to
/// `choice_resolution`'s default chosen-effect drain on synthetic indices.
pub(super) fn resolve_ready_units_for_influence_choice(
    state: &mut GameState,
    player_idx: usize,
    choice_index: usize,
    choice: PendingChoice,
    undo: Option<&mut UndoStack>,
) -> Result<Option<PendingChoice>, ResolveChoiceError> {
    let ChoiceResolution::ReadyUnitsForInfluenceSelect {
        ref eligible_unit_indices,
        max_level,
        cost_per_level,
    } = choice.resolution
    else {
        return Err(ResolveChoiceError::InternalError(
            "unexpected Ready Units for Influence choice".to_string(),
        ));
    };

    if choice_index == 0 {
        resume_continuation(state, player_idx, choice.card_id, choice.continuation, undo);
        return Ok(None);
    }

    let unit_idx_in_list = choice_index - 1;
    let Some(&unit_idx) = eligible_unit_indices.get(unit_idx_in_list) else {
        return Ok(Some(choice));
    };

    let (unit_level, is_spent) = {
        let Some(unit) = state.players[player_idx].units.get(unit_idx) else {
            return Err(ResolveChoiceError::InternalError(format!(
                "ReadyUnitsForInfluenceSelect: unit index {unit_idx} out of bounds"
            )));
        };
        (unit.level as u32, unit.state == UnitState::Spent)
    };
    if !is_spent {
        return Err(ResolveChoiceError::InternalError(
            "ReadyUnitsForInfluenceSelect: selected unit is not spent".to_string(),
        ));
    }

    let cost = unit_level.saturating_mul(cost_per_level);
    let Some(remaining_influence) = state.players[player_idx].influence_points.checked_sub(cost)
    else {
        return Err(ResolveChoiceError::InternalError(format!(
            "ReadyUnitsForInfluenceSelect: insufficient influence ({} < {cost})",
            state.players[player_idx].influence_points
        )));
    };

    let source_card_id = choice.card_id;
    state.players[player_idx].influence_points = remaining_influence;
    state.players[player_idx].units[unit_idx].state = UnitState::Ready;

    match resolve_ready_units_for_influence_step(state, player_idx, max_level, cost_per_level) {
        ResolveResult::NeedsChoiceWith(options, resolution) => {
            state.players[player_idx].pending.active =
                Some(ActivePending::Choice(PendingChoice {
                    card_id: source_card_id,
                    skill_id: None,
                    unit_instance_id: None,
                    options,
                    continuation: choice.continuation,
                    movement_bonus_applied: false,
                    resolution,
                }));
        }
        _ => {
            resume_continuation(
                state,
                player_idx,
                source_card_id,
                choice.continuation,
                undo,
            );
        }
    }
    Ok(None)
}
