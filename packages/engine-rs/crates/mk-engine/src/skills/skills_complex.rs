//! Complex skill handlers: puppet master, shapeshift, secret ways, regenerate,
//! dueling, invocation, polarization, curse, forked lightning, know your prey.

use mk_data::cards::CARD_WOUND;
use mk_data::skills::{CURSE_ARMOR_REDUCTION, CURSE_ATTACK_REDUCTION};
use mk_types::enums::*;
use mk_types::ids::{CardId, SkillId};
use mk_types::state::*;
use mk_types::pending::ActivePending;

use crate::combat_resolution;
use crate::undo::UndoStack;

use crate::action_result::{ApplyError, ApplyResult};
use super::activation as skills;


// =============================================================================
// Puppet Master + Shapeshift skill handlers
// =============================================================================

/// Compute halved (rounded up) attack values grouped by element for a kept enemy token.
/// Multi-attack enemies (`def.attacks` non-empty) sum `damage.div_ceil(2)` per attack element
/// because `def.attack` is 0 for most multi-attack definitions.
pub(crate) fn compute_puppet_master_attacks(token: &KeptEnemyToken) -> ElementalValues {
    let mut ev = ElementalValues::default();
    if let Some(attacks) = mk_data::enemies::get_enemy(token.enemy_id.as_str())
        .and_then(|d| d.attacks)
        .filter(|a| !a.is_empty())
    {
        for atk in attacks {
            let dmg = atk.damage.div_ceil(2);
            if dmg > 0 {
                crate::combat::add_to_elemental(&mut ev, atk.element, dmg);
            }
        }
    } else {
        let dmg = token.attack.div_ceil(2);
        if dmg > 0 {
            crate::combat::add_to_elemental(&mut ev, token.attack_element, dmg);
        }
    }
    ev
}

/// Phase-legal `(allow_attack, allow_block)` flags for expending a kept token with Puppet Master.
pub(crate) fn puppet_master_expend_modes(state: &GameState, player_idx: usize) -> (bool, bool) {
    let allow_attack = crate::combat::phase_allows_melee_attack(state, player_idx);
    let allow_block = crate::pvp::combat_phase_for_state(state) == Some(CombatPhase::Block);
    (allow_attack, allow_block)
}

/// Indices into `player.kept_enemy_tokens` usable in the current combat phase.
/// Excludes zero-attack tokens (e.g. summoners deferred to `#1482`) during Attack
/// so they cannot be discarded for zero effect; Block remains available in Block phase.
fn puppet_master_usable_token_indices(state: &GameState, player_idx: usize) -> Vec<usize> {
    let (phase_attack, phase_block) = puppet_master_expend_modes(state, player_idx);
    if !phase_attack && !phase_block {
        return Vec::new();
    }
    state.players[player_idx]
        .kept_enemy_tokens
        .iter()
        .enumerate()
        .filter_map(|(idx, token)| {
            let can_attack = phase_attack && compute_puppet_master_attacks(token).total() > 0;
            (can_attack || phase_block).then_some(idx)
        })
        .collect()
}

/// Whether `player_idx` can currently expend a kept enemy token via Puppet Master.
pub(crate) fn puppet_master_can_expend(state: &GameState, player_idx: usize) -> bool {
    !puppet_master_usable_token_indices(state, player_idx).is_empty()
}

/// Map a `PuppetMasterUseMode` option index to `Some(true)` (Attack) or `Some(false)` (Block).
pub(crate) fn puppet_master_use_mode_is_attack(
    allow_attack: bool,
    allow_block: bool,
    choice_index: usize,
) -> Option<bool> {
    match (allow_attack, allow_block, choice_index) {
        (true, _, 0) => Some(true),
        (true, true, 1) | (false, true, 0) => Some(false),
        _ => None,
    }
}

pub(crate) fn apply_puppet_master(
    state: &mut GameState,
    player_idx: usize,
    skill_id: &SkillId,
) -> Result<ApplyResult, ApplyError> {
    let can_keep = !state.players[player_idx].keepable_enemy_tokens.is_empty();
    let can_expend = puppet_master_can_expend(state, player_idx);

    match (can_keep, can_expend) {
        (true, true) => {
            super::set_skill_placeholder_choice(
                state,
                player_idx,
                skill_id,
                2,
                mk_types::pending::ChoiceResolution::PuppetMasterMode,
            );
        }
        (true, false) => start_puppet_master_keep(state, player_idx, skill_id),
        (false, true) => start_puppet_master_expend(state, player_idx, skill_id)?,
        (false, false) => {
            return Err(ApplyError::InternalError(
                "Puppet Master: no keepable defeated enemies or usable kept tokens".into(),
            ));
        }
    }

    Ok(ApplyResult {
        needs_reenumeration: true,
        game_ended: false,
        events: Vec::new(),
    })
}

fn start_puppet_master_keep(
    state: &mut GameState,
    player_idx: usize,
    skill_id: &SkillId,
) {
    let keepable_len = state.players[player_idx].keepable_enemy_tokens.len();
    if keepable_len == 1 {
        let token = state.players[player_idx].keepable_enemy_tokens.remove(0);
        state.players[player_idx].kept_enemy_tokens.push(token);
    } else if keepable_len > 1 {
        let token_indices: Vec<usize> = (0..keepable_len).collect();
        super::set_skill_placeholder_choice(
            state,
            player_idx,
            skill_id,
            token_indices.len(),
            mk_types::pending::ChoiceResolution::PuppetMasterKeepSelect { token_indices },
        );
    }
}

fn start_puppet_master_expend(
    state: &mut GameState,
    player_idx: usize,
    skill_id: &SkillId,
) -> Result<(), ApplyError> {
    let usable_indices = puppet_master_usable_token_indices(state, player_idx);
    if usable_indices.is_empty() {
        return Err(ApplyError::InternalError(
            "Puppet Master: no usable kept enemy tokens".into(),
        ));
    }
    if usable_indices.len() == 1 {
        setup_puppet_master_use_mode(state, player_idx, skill_id, usable_indices[0]);
    } else {
        super::set_skill_placeholder_choice(
            state,
            player_idx,
            skill_id,
            usable_indices.len(),
            mk_types::pending::ChoiceResolution::PuppetMasterSelectToken {
                token_indices: usable_indices,
            },
        );
    }
    Ok(())
}

pub(crate) fn execute_puppet_master_mode(
    state: &mut GameState,
    player_idx: usize,
    skill_id: &SkillId,
    choice_index: usize,
) -> Result<(), String> {
    match choice_index {
        0 => {
            if state.players[player_idx].keepable_enemy_tokens.is_empty() {
                return Err("Puppet Master: no keepable defeated enemies".into());
            }
            start_puppet_master_keep(state, player_idx, skill_id);
            Ok(())
        }
        1 => {
            if !puppet_master_can_expend(state, player_idx) {
                return Err("Puppet Master: cannot expend a kept token in this phase".into());
            }
            start_puppet_master_expend(state, player_idx, skill_id).map_err(|e| format!("{e:?}"))
        }
        _ => Err("Puppet Master: invalid mode choice index".into()),
    }
}

pub(crate) fn execute_puppet_master_keep_select(
    state: &mut GameState,
    player_idx: usize,
    token_index: usize,
) -> Result<(), String> {
    let player = &mut state.players[player_idx];
    if token_index >= player.keepable_enemy_tokens.len() {
        return Err("Puppet Master: keepable enemy token index out of range".into());
    }
    let token = player.keepable_enemy_tokens.remove(token_index);
    player.kept_enemy_tokens.push(token);
    Ok(())
}

fn setup_puppet_master_use_mode(
    state: &mut GameState,
    player_idx: usize,
    skill_id: &SkillId,
    token_index: usize,
) {
    let (phase_attack, allow_block) = puppet_master_expend_modes(state, player_idx);
    let token = &state.players[player_idx].kept_enemy_tokens[token_index];
    let attack_elements = compute_puppet_master_attacks(token);
    let allow_attack = phase_attack && attack_elements.total() > 0;
    let option_count = usize::from(allow_attack) + usize::from(allow_block);
    if option_count == 0 {
        return;
    }

    let block_value = token.armor.div_ceil(2);
    let block_element = derive_block_element_from_enemy(token.enemy_id.as_str());

    super::set_skill_placeholder_choice(
        state,
        player_idx,
        skill_id,
        option_count,
        mk_types::pending::ChoiceResolution::PuppetMasterUseMode {
            token_index,
            allow_attack,
            allow_block,
            attack_elements,
            block_value,
            block_element,
        },
    );
}


/// Derive block element from enemy resistances.
pub(crate) fn derive_block_element_from_enemy(enemy_id: &str) -> Element {
    let def = mk_data::enemies::get_enemy(enemy_id);
    let resistances = def.map(|d| d.resistances).unwrap_or(&[]);

    let has_fire = resistances.contains(&ResistanceElement::Fire);
    let has_ice = resistances.contains(&ResistanceElement::Ice);

    match (has_fire, has_ice) {
        (true, true) => Element::ColdFire,
        (true, false) => Element::Ice,
        (false, true) => Element::Fire,
        (false, false) => Element::Physical,
    }
}


pub(crate) fn execute_puppet_master_select_token(
    state: &mut GameState,
    player_idx: usize,
    skill_id: &SkillId,
    token_index: usize,
) {
    setup_puppet_master_use_mode(state, player_idx, skill_id, token_index);
}


#[allow(clippy::too_many_arguments)]
pub(crate) fn execute_puppet_master_use_mode(
    state: &mut GameState,
    player_idx: usize,
    token_index: usize,
    allow_attack: bool,
    allow_block: bool,
    choice_index: usize,
    attack_elements: ElementalValues,
    block_value: u32,
    block_element: Element,
) -> Result<(), String> {
    let is_attack = puppet_master_use_mode_is_attack(allow_attack, allow_block, choice_index)
        .ok_or_else(|| "Puppet Master: invalid use mode index".to_string())?;
    if token_index >= state.players[player_idx].kept_enemy_tokens.len() {
        return Err("Puppet Master: kept enemy token index out of range".into());
    }

    let token = state.players[player_idx].kept_enemy_tokens.remove(token_index);
    // If this physical token is still a defeated MapToken/VolkareTroop in the active
    // combat, let `reconcile_combat_tokens` discard it once at `end_combat` instead of
    // discarding it twice.
    let deferred_to_combat_end = token.token_id.as_ref().is_some_and(|tid| {
        state.combat.as_deref().is_some_and(|combat| {
            combat.enemies.iter().any(|enemy| {
                enemy.is_defeated
                    && matches!(
                        enemy.origin,
                        CombatEnemyOrigin::MapToken { .. } | CombatEnemyOrigin::VolkareTroop { .. }
                    )
                    && enemy.token_id() == Some(tid)
            })
        })
    });
    if !deferred_to_combat_end {
        crate::combat::discard_kept_enemy_token(&token, &mut state.enemy_tokens);
    }

    if is_attack {
        for (element, amount) in [
            (Element::Physical, attack_elements.physical),
            (Element::Fire, attack_elements.fire),
            (Element::Ice, attack_elements.ice),
            (Element::ColdFire, attack_elements.cold_fire),
        ] {
            if amount > 0 {
                crate::combat::apply_attack_with_modifiers(
                    state,
                    player_idx,
                    amount,
                    CombatType::Melee,
                    element,
                );
            }
        }
    } else {
        let acc = &mut state.players[player_idx].combat_accumulator;
        acc.block += block_value;
        crate::combat::add_to_elemental(&mut acc.block_elements, block_element, block_value);
    }
    Ok(())
}


pub(crate) fn apply_shapeshift(
    state: &mut GameState,
    player_idx: usize,
    skill_id: &SkillId,
) -> Result<ApplyResult, ApplyError> {
    use mk_types::pending::{ChoiceResolution, ShapeshiftCardOption};

    let player = &state.players[player_idx];
    let mut options: Vec<ShapeshiftCardOption> = Vec::new();

    for (hand_index, card_id) in player.hand.iter().enumerate() {
        if classify_basic_action_for_shapeshift(card_id.as_str()).is_some() {
            options.push(ShapeshiftCardOption {
                hand_index,
                card_id: card_id.clone(),
            });
        }
    }

    if options.is_empty() {
        return Err(ApplyError::InternalError(
            "Shapeshift: no eligible basic action cards in hand".into(),
        ));
    }

    if options.len() == 1 {
        // Single card: go straight to type selection
        let opt = options[0].clone();
        setup_shapeshift_type_select(state, player_idx, skill_id, &opt);
    } else {
        super::set_skill_placeholder_choice(
            state,
            player_idx,
            skill_id,
            options.len(),
            ChoiceResolution::ShapeshiftCardSelect { options },
        );
    }

    Ok(ApplyResult {
        needs_reenumeration: true,
        game_ended: false,
        events: Vec::new(),
    })
}


const ALL_SHAPESHIFT_TARGETS: [mk_types::modifier::ShapeshiftTarget; 3] = [
    mk_types::modifier::ShapeshiftTarget::Move,
    mk_types::modifier::ShapeshiftTarget::Attack,
    mk_types::modifier::ShapeshiftTarget::Block,
];

fn classify_shapeshift_leaf(
    effect: &mk_types::effect::CardEffect,
) -> Option<(mk_types::modifier::ShapeshiftTarget, u32, Option<Element>)> {
    use mk_types::effect::CardEffect;
    use mk_types::modifier::ShapeshiftTarget;

    match effect {
        CardEffect::GainMove { amount } => Some((ShapeshiftTarget::Move, *amount, None)),
        CardEffect::GainAttack {
            amount,
            combat_type: CombatType::Melee,
            element,
        } => Some((ShapeshiftTarget::Attack, *amount, Some(*element))),
        CardEffect::GainBlock { amount, element } => {
            Some((ShapeshiftTarget::Block, *amount, Some(*element)))
        }
        _ => None,
    }
}

/// Collect eligible fixed Move/Melee-Attack/Block leaves from `effect`, descending
/// into `Choice`, `Compound`, `Conditional`, and `Scaling` (excluding `DiscardCost`,
/// `Ranged`/`Siege`, `ColdToughnessBlock`, and `TerrainBasedBlock`).
fn collect_shapeshift_leaves(
    effect: &mk_types::effect::CardEffect,
    out: &mut Vec<(mk_types::modifier::ShapeshiftTarget, u32, Option<Element>)>,
) {
    use mk_types::effect::CardEffect;

    match effect {
        CardEffect::Choice { options } => {
            for option in options {
                collect_shapeshift_leaves(option, out);
            }
        }
        CardEffect::Compound { effects } => {
            for sub in effects {
                collect_shapeshift_leaves(sub, out);
            }
        }
        CardEffect::Conditional {
            then_effect,
            else_effect,
            ..
        } => {
            collect_shapeshift_leaves(then_effect, out);
            if let Some(else_eff) = else_effect.as_deref() {
                collect_shapeshift_leaves(else_eff, out);
            }
        }
        CardEffect::Scaling { base_effect, .. } => {
            collect_shapeshift_leaves(base_effect, out);
        }
        _ => {
            if let Some(leaf) = classify_shapeshift_leaf(effect) {
                out.push(leaf);
            }
        }
    }
}

/// Classify a card as a Basic Action eligible for Shapeshift (including hero-specific
/// Basic Actions, excluding Wounds and cards without eligible fixed M/A/B leaves).
/// Returns `(original_type, amount, element)` for the first eligible leaf across
/// `basic_effect` then `powered_effect`.
pub(crate) fn classify_basic_action_for_shapeshift(
    card_id: &str,
) -> Option<(mk_types::modifier::ShapeshiftTarget, u32, Option<Element>)> {
    if card_id == mk_data::cards::CARD_WOUND {
        return None;
    }
    let def = mk_data::cards::get_card(card_id)?;
    if def.card_type != DeedCardType::BasicAction || shapeshift_target_types(card_id).is_empty() {
        return None;
    }

    classify_effect_for_shapeshift(&def.basic_effect)
        .or_else(|| classify_effect_for_shapeshift(&def.powered_effect))
}

pub(crate) fn classify_effect_for_shapeshift(
    effect: &mk_types::effect::CardEffect,
) -> Option<(mk_types::modifier::ShapeshiftTarget, u32, Option<Element>)> {
    let mut leaves = Vec::new();
    collect_shapeshift_leaves(effect, &mut leaves);
    leaves.into_iter().next()
}

/// Compute reachable Shapeshift target types for `card_id` in deterministic
/// `[Move, Attack, Block]` order, keeping only targets that change either
/// `basic_effect` or `powered_effect`.
pub(crate) fn shapeshift_target_types(
    card_id: &str,
) -> Vec<mk_types::modifier::ShapeshiftTarget> {
    if card_id == mk_data::cards::CARD_WOUND {
        return Vec::new();
    }
    let Some(def) = mk_data::cards::get_card(card_id) else {
        return Vec::new();
    };
    if def.card_type != DeedCardType::BasicAction {
        return Vec::new();
    }

    ALL_SHAPESHIFT_TARGETS
        .into_iter()
        .filter(|&target| {
            transform_effect_for_shapeshift(&def.basic_effect, target).1
                || transform_effect_for_shapeshift(&def.powered_effect, target).1
        })
        .collect()
}

/// Transform eligible fixed Move/Melee-Attack/Block leaves within `effect` to
/// `target_type`, preserving each leaf's element (Move -> Physical Attack/Block;
/// Attack/Block -> same Element; -> Move drops Element). Returns `(effect, changed)`.
pub(crate) fn transform_effect_for_shapeshift(
    effect: &mk_types::effect::CardEffect,
    target_type: mk_types::modifier::ShapeshiftTarget,
) -> (mk_types::effect::CardEffect, bool) {
    use mk_types::effect::CardEffect;
    use mk_types::modifier::ShapeshiftTarget;

    if let Some((orig, amount, element)) = classify_shapeshift_leaf(effect) {
        if orig != target_type {
            let converted = match target_type {
                ShapeshiftTarget::Move => CardEffect::GainMove { amount },
                ShapeshiftTarget::Attack => CardEffect::GainAttack {
                    amount,
                    combat_type: CombatType::Melee,
                    element: element.unwrap_or(Element::Physical),
                },
                ShapeshiftTarget::Block => CardEffect::GainBlock {
                    amount,
                    element: element.unwrap_or(Element::Physical),
                },
            };
            return (converted, true);
        }
        return (effect.clone(), false);
    }

    match effect {
        CardEffect::Choice { options } => {
            let orig_leaves: Vec<_> = options
                .iter()
                .filter_map(classify_shapeshift_leaf)
                .collect();
            let mut introduced_change = false;
            let mut seen_leaves = Vec::new();
            let mut new_options = Vec::with_capacity(options.len());
            for opt in options {
                let (transformed, opt_changed) = transform_effect_for_shapeshift(opt, target_type);
                let leaf = classify_shapeshift_leaf(&transformed);
                if let Some(leaf) = leaf {
                    if seen_leaves.contains(&leaf) {
                        continue;
                    }
                    seen_leaves.push(leaf);
                }
                if opt_changed && leaf.is_none_or(|l| !orig_leaves.contains(&l)) {
                    introduced_change = true;
                }
                new_options.push(transformed);
            }
            if !introduced_change {
                (effect.clone(), false)
            } else {
                (CardEffect::Choice { options: new_options }, true)
            }
        }
        CardEffect::Compound { effects } => {
            let mut changed = false;
            let mut new_effects = Vec::with_capacity(effects.len());
            for sub in effects {
                // Per FAQ, converting Cold Toughness powered to Move or Attack
                // converts only the base Ice Block 5 and drops the block-scaling bonus.
                if target_type != ShapeshiftTarget::Block
                    && matches!(
                        sub,
                        CardEffect::ApplyModifier {
                            effect: mk_types::modifier::ModifierEffect::ColdToughnessBlock { .. },
                            ..
                        }
                    )
                {
                    continue;
                }
                let (transformed, sub_changed) = transform_effect_for_shapeshift(sub, target_type);
                changed |= sub_changed;
                new_effects.push(transformed);
            }
            if !changed {
                (effect.clone(), false)
            } else if new_effects.len() == 1 {
                (new_effects.pop().unwrap(), true)
            } else {
                (CardEffect::Compound { effects: new_effects }, true)
            }
        }
        CardEffect::Conditional {
            condition,
            then_effect,
            else_effect,
        } => {
            let (new_then, then_changed) = transform_effect_for_shapeshift(then_effect, target_type);
            let (new_else, else_changed) = match else_effect.as_deref() {
                Some(else_eff) => {
                    let (t, c) = transform_effect_for_shapeshift(else_eff, target_type);
                    (Some(Box::new(t)), c)
                }
                None => (None, false),
            };
            if !then_changed && !else_changed {
                (effect.clone(), false)
            } else {
                (
                    CardEffect::Conditional {
                        condition: condition.clone(),
                        then_effect: Box::new(new_then),
                        else_effect: new_else,
                    },
                    true,
                )
            }
        }
        CardEffect::Scaling { base_effect, .. } => {
            // Converting a scaled base effect (e.g., Cold Toughness powered in PvP)
            // transforms only the base effect and drops the block-scaling bonus.
            let (transformed, changed) = transform_effect_for_shapeshift(base_effect, target_type);
            if changed {
                (transformed, true)
            } else {
                (effect.clone(), false)
            }
        }
        _ => (effect.clone(), false),
    }
}

fn introduced_shapeshift_leaves(
    orig: &mk_types::effect::CardEffect,
    transformed: &mk_types::effect::CardEffect,
) -> Vec<(mk_types::modifier::ShapeshiftTarget, u32, Option<Element>)> {
    use mk_types::effect::CardEffect;

    match (orig, transformed) {
        (
            CardEffect::Choice { options: orig_opts },
            CardEffect::Choice { options: new_opts },
        ) => {
            let orig_leaves: Vec<_> = orig_opts
                .iter()
                .filter_map(classify_shapeshift_leaf)
                .collect();
            new_opts
                .iter()
                .filter_map(classify_shapeshift_leaf)
                .filter(|leaf| !orig_leaves.contains(leaf))
                .collect()
        }
        _ => {
            let mut leaves = Vec::new();
            collect_shapeshift_leaves(transformed, &mut leaves);
            let mut orig_leaves = Vec::new();
            collect_shapeshift_leaves(orig, &mut orig_leaves);
            leaves
                .into_iter()
                .filter(|leaf| !orig_leaves.contains(leaf))
                .collect()
        }
    }
}

/// Summarize qualifying transformed leaves for `card_id` converted to `target_type`:
/// returns `(uniform_amount, max_amount, uniform_element)` across all basic/powered
/// leaves genuinely introduced by the transformation.
pub(crate) fn shapeshift_target_summary(
    card_id: &str,
    target_type: mk_types::modifier::ShapeshiftTarget,
) -> (Option<u32>, u32, Option<Element>) {
    let Some(def) = mk_data::cards::get_card(card_id) else {
        return (None, 0, None);
    };
    let mut introduced = Vec::new();
    for raw in [&def.basic_effect, &def.powered_effect] {
        let (transformed, changed) = transform_effect_for_shapeshift(raw, target_type);
        if changed {
            introduced.extend(introduced_shapeshift_leaves(raw, &transformed));
        }
    }
    let Some(&(_, first_amt, first_elem)) = introduced.first() else {
        return (None, 0, None);
    };
    let uniform_amount = introduced
        .iter()
        .all(|&(_, amt, _)| amt == first_amt)
        .then_some(first_amt);
    let max_amount = introduced
        .iter()
        .map(|&(_, amt, _)| amt)
        .max()
        .unwrap_or(0);
    let uniform_element = introduced
        .iter()
        .all(|&(_, _, elem)| elem == first_elem)
        .then_some(first_elem)
        .flatten();
    (uniform_amount, max_amount, uniform_element)
}

/// Find the first `ShapeshiftActive` modifier matching `card_id` for `player_idx`
/// that introduces a genuinely new, combat-phase-useful transformation for `effect`,
/// returning `(modifier_index, transformed_effect)`.
fn find_transforming_shapeshift(
    state: &GameState,
    player_idx: usize,
    card_id: &str,
    effect: &mk_types::effect::CardEffect,
) -> Option<(usize, mk_types::effect::CardEffect)> {
    use mk_types::effect::CardEffect;

    let player_id = &state.players[player_idx].id;
    state.active_modifiers.iter().enumerate().find_map(|(idx, m)| {
        if !crate::modifiers::modifier_applies_to_player(m, player_id) {
            return None;
        }
        match &m.effect {
            mk_types::modifier::ModifierEffect::ShapeshiftActive {
                target_card_id,
                target_type,
                ..
            } if target_card_id.as_str() == card_id => {
                if let CardEffect::Conditional {
                    condition,
                    then_effect,
                    else_effect,
                } = effect
                {
                    let active_branch = if crate::effect_queue::evaluate_condition(
                        state, player_idx, condition,
                    ) {
                        Some(then_effect.as_ref())
                    } else {
                        else_effect.as_deref()
                    };
                    if !active_branch
                        .is_some_and(|branch| transform_effect_for_shapeshift(branch, *target_type).1)
                    {
                        return None;
                    }
                }
                let (transformed, changed) =
                    transform_effect_for_shapeshift(effect, *target_type);
                if !changed {
                    return None;
                }
                if let (
                    CardEffect::Choice { options: orig_opts },
                    CardEffect::Choice { options: new_opts },
                ) = (effect, &transformed)
                {
                    let orig_leaves: Vec<_> = orig_opts
                        .iter()
                        .filter_map(classify_shapeshift_leaf)
                        .collect();
                    let has_useful_new_option = new_opts.iter().any(|opt| {
                        let phase_useful =
                            crate::pvp::combat_phase_for_state(state).is_none_or(|phase| {
                                !crate::legal_actions::cards::is_combat_effect_dominated(
                                    state, player_idx, phase, opt,
                                )
                            });
                        phase_useful
                            && classify_shapeshift_leaf(opt)
                                .is_some_and(|leaf| !orig_leaves.contains(&leaf))
                    });
                    if !has_useful_new_option {
                        return None;
                    }
                }
                Some((idx, transformed))
            }
            _ => None,
        }
    })
}

/// Apply the first transforming `ShapeshiftActive` modifier for `card_id` without
/// consuming it. Returns `Cow::Owned` iff the effect was transformed.
pub(crate) fn apply_shapeshift_for_card<'a>(
    state: &GameState,
    player_idx: usize,
    card_id: &str,
    effect: &'a mk_types::effect::CardEffect,
) -> std::borrow::Cow<'a, mk_types::effect::CardEffect> {
    match find_transforming_shapeshift(state, player_idx, card_id, effect) {
        Some((_, transformed)) => std::borrow::Cow::Owned(transformed),
        None => std::borrow::Cow::Borrowed(effect),
    }
}

/// Consume the first transforming `ShapeshiftActive` modifier matching `card_id`
/// for `effect`, returning `true` if a charge was consumed.
pub(crate) fn consume_shapeshift_charge(
    state: &mut GameState,
    player_idx: usize,
    card_id: &str,
    effect: &mk_types::effect::CardEffect,
) -> bool {
    let Some((idx, _)) = find_transforming_shapeshift(state, player_idx, card_id, effect) else {
        return false;
    };
    state.active_modifiers.remove(idx);
    true
}

/// Apply and consume the first transforming `ShapeshiftActive` modifier for `card_id`.
pub(crate) fn consume_shapeshift_for_card(
    state: &mut GameState,
    player_idx: usize,
    card_id: &str,
    effect: mk_types::effect::CardEffect,
) -> mk_types::effect::CardEffect {
    let Some((idx, transformed)) = find_transforming_shapeshift(state, player_idx, card_id, &effect)
    else {
        return effect;
    };
    state.active_modifiers.remove(idx);
    transformed
}


pub(crate) fn setup_shapeshift_type_select(
    state: &mut GameState,
    player_idx: usize,
    skill_id: &SkillId,
    card_opt: &mk_types::pending::ShapeshiftCardOption,
) {
    let target_types = shapeshift_target_types(card_opt.card_id.as_str());

    super::set_skill_placeholder_choice(
        state,
        player_idx,
        skill_id,
        target_types.len(),
        mk_types::pending::ChoiceResolution::ShapeshiftTypeSelect {
            card_id: card_opt.card_id.clone(),
            hand_index: card_opt.hand_index,
        },
    );
}


pub(crate) fn execute_shapeshift_card_select(
    state: &mut GameState,
    player_idx: usize,
    skill_id: &SkillId,
    options: &[mk_types::pending::ShapeshiftCardOption],
    choice_index: usize,
) {
    if choice_index < options.len() {
        let opt = options[choice_index].clone();
        setup_shapeshift_type_select(state, player_idx, skill_id, &opt);
    }
}


pub(crate) fn execute_shapeshift_type_select(
    state: &mut GameState,
    player_idx: usize,
    skill_id: &SkillId,
    card_id: &CardId,
    choice_index: usize,
) {
    use mk_types::modifier::{ModifierDuration, ModifierEffect, ModifierScope, ShapeshiftTarget};

    let target_types = shapeshift_target_types(card_id.as_str());
    let Some(&target_type) = target_types.get(choice_index) else {
        return;
    };

    // Per-leaf elements are preserved dynamically at transformation time.
    let (_, _, summary_element) = shapeshift_target_summary(card_id.as_str(), target_type);
    let (combat_type, new_element) = match target_type {
        ShapeshiftTarget::Move => (None, None),
        ShapeshiftTarget::Attack => (
            Some(CombatType::Melee),
            Some(summary_element.unwrap_or(Element::Physical)),
        ),
        ShapeshiftTarget::Block => (
            None,
            Some(summary_element.unwrap_or(Element::Physical)),
        ),
    };

    skills::push_skill_modifier(
        state,
        player_idx,
        skill_id,
        ModifierDuration::Turn,
        ModifierScope::SelfScope,
        ModifierEffect::ShapeshiftActive {
            target_card_id: card_id.clone(),
            target_type,
            choice_index: None,
            combat_type,
            element: new_element,
        },
    );
}


/// Check if the player has any basic action card in hand eligible for Shapeshift,
/// optionally excluding a hand slot (e.g. a card being evaluated for playability).
pub(crate) fn has_shapeshift_eligible_cards_excluding(
    state: &GameState,
    player_idx: usize,
    excluded_hand_index: Option<usize>,
) -> bool {
    let player = &state.players[player_idx];
    player.hand.iter().enumerate().any(|(idx, card_id)| {
        excluded_hand_index != Some(idx)
            && classify_basic_action_for_shapeshift(card_id.as_str()).is_some()
    })
}


// =============================================================================
// Goldyx Flight, Secret Ways, Regenerate, Dueling skill handlers
// =============================================================================

fn is_valid_flight_destination(
    state: &GameState,
    player_idx: usize,
    coord: mk_types::hex::HexCoord,
) -> bool {
    crate::movement::is_safe_space(state, player_idx, coord)
        && !crate::movement::is_hex_prohibited_by_modifiers(state, player_idx, coord)
}

/// Compute legal safe-space move destinations up to distance 2, sorted deterministically
/// by `(move_cost, coord.q, coord.r)`.
///
/// - Distance 0 (`include_stay == true`): current position with `move_cost: 0` if `is_safe_space`.
/// - Distance 1 (`neighbors`): `move_cost: 0` if `is_safe_space` and not terrain-prohibited.
/// - Distance 2 (`hexes_within_distance_2` minus distance <= 1): included only when
///   `dist2_move_cost` is `Some(cost)`, destination is a valid safe space, and at least one
///   common neighbor exists in `state.map.hexes` (revealed intermediate hex).
pub(crate) fn safe_space_move_destinations(
    state: &GameState,
    player_idx: usize,
    dist2_move_cost: Option<u32>,
    include_stay: bool,
) -> Vec<mk_types::pending::FlightOption> {
    use mk_types::pending::FlightOption;

    let player = &state.players[player_idx];
    let Some(pos) = player.position else {
        return Vec::new();
    };

    let mut options = Vec::new();
    if include_stay && crate::movement::is_safe_space(state, player_idx, pos) {
        options.push(FlightOption {
            coord: pos,
            move_cost: 0,
        });
    }

    let pos_neighbors = pos.neighbors();

    for coord in pos_neighbors {
        if is_valid_flight_destination(state, player_idx, coord) {
            options.push(FlightOption {
                coord,
                move_cost: 0,
            });
        }
    }

    if let Some(cost) = dist2_move_cost {
        for coord in pos.hexes_within_distance_2() {
            if pos.distance(coord) != 2 {
                continue;
            }
            if !is_valid_flight_destination(state, player_idx, coord) {
                continue;
            }
            let has_revealed_bridge = coord
                .neighbors()
                .iter()
                .any(|mid| pos_neighbors.contains(mid) && state.map.hexes.contains_key(&mid.key()));
            if has_revealed_bridge {
                options.push(FlightOption {
                    coord,
                    move_cost: cost,
                });
            }
        }
    }

    options.sort_by_key(|opt| (opt.move_cost, opt.coord.q, opt.coord.r));
    options
}

/// Compute all legal destination options for Goldyx's Flight, sorted deterministically
/// by `(move_cost, coord.q, coord.r)`.
///
/// - Distance 1 (`neighbors`): `move_cost: 0` if `is_safe_space` and not terrain-prohibited.
/// - Distance 2 (`hexes_within_distance_2` minus distance <= 1): `move_cost: 2` only when
///   `player.move_points >= 2`, destination is a valid flight space, and at least one common
///   neighbor exists in `state.map.hexes` (revealed intermediate hex).
pub(crate) fn flight_destinations(
    state: &GameState,
    player_idx: usize,
) -> Vec<mk_types::pending::FlightOption> {
    let dist2_move_cost = (state.players[player_idx].move_points >= 2).then_some(2);
    safe_space_move_destinations(state, player_idx, dist2_move_cost, false)
}

pub(crate) fn apply_flight(
    state: &mut GameState,
    player_idx: usize,
    skill_id: &SkillId,
    undo: Option<&mut UndoStack>,
) -> Result<ApplyResult, ApplyError> {
    use mk_types::pending::ChoiceResolution;

    let options = flight_destinations(state, player_idx);
    if options.is_empty() {
        return Err(ApplyError::InternalError(
            "Flight: no safe destinations available".into(),
        ));
    }

    if options.len() == 1 {
        execute_flight_destination(state, player_idx, &options[0], undo)
            .map_err(ApplyError::InternalError)?;
    } else {
        super::set_skill_placeholder_choice(
            state,
            player_idx,
            skill_id,
            options.len(),
            ChoiceResolution::FlightDestination { options },
        );
    }

    Ok(ApplyResult {
        needs_reenumeration: true,
        game_ended: false,
        events: Vec::new(),
    })
}

pub(crate) fn execute_flight_destination(
    state: &mut GameState,
    player_idx: usize,
    option: &mk_types::pending::FlightOption,
    undo: Option<&mut UndoStack>,
) -> Result<(), String> {
    let from = state.players[player_idx]
        .position
        .ok_or_else(|| "Flight: player has no position".to_string())?;
    if state.players[player_idx].move_points < option.move_cost {
        return Err("Flight: insufficient move points".to_string());
    }
    if option.coord == from {
        if !crate::movement::is_safe_space(state, player_idx, option.coord) {
            return Err("Flight: starting space is not a safe space".to_string());
        }
        return Ok(());
    }
    if !is_valid_flight_destination(state, player_idx, option.coord) {
        return Err("Flight: destination is not a safe space".to_string());
    }

    let player = &mut state.players[player_idx];
    crate::movement::record_move_step(player, from, option.coord);
    player.move_points -= option.move_cost;
    player.position = Some(option.coord);
    player.flags.insert(PlayerFlags::HAS_MOVED_THIS_TURN);
    player.units_recruited_this_interaction.clear();

    let mut revealed =
        crate::movement::reveal_garrison_at_adjacent_sites(state, player_idx, from, option.coord);
    if let Some(hex) = state.map.hexes.get_mut(&option.coord.key()) {
        if let Some(ref mut ruins_token) = hex.ruins_token {
            if !ruins_token.is_revealed {
                ruins_token.is_revealed = true;
                revealed = true;
            }
        }
    }
    if revealed {
        if let Some(u) = undo {
            u.set_checkpoint();
        }
    }

    Ok(())
}

fn has_lake_safe_modifier(state: &GameState, player_idx: usize) -> bool {
    use mk_types::modifier::{ModifierEffect, TerrainOrAll};
    let player_id = &state.players[player_idx].id;
    state.active_modifiers.iter().any(|m| {
        crate::modifiers::modifier_applies_to_player(m, player_id)
            && matches!(
                m.effect,
                ModifierEffect::TerrainSafe {
                    terrain: TerrainOrAll::Specific(mk_types::enums::Terrain::Lake)
                }
            )
    })
}

/// Whether Braevalar's Secret Ways can immediately consume an active `Immediate` Blue token.
pub(crate) fn can_secret_ways_spend_immediate_blue(
    state: &GameState,
    player_idx: usize,
) -> bool {
    !has_lake_safe_modifier(state, player_idx)
        && crate::mana::can_pay_color_using_immediate_mana(state, player_idx, ManaColor::Blue)
}

pub(crate) fn apply_secret_ways(
    state: &mut GameState,
    player_idx: usize,
    skill_id: &SkillId,
) -> Result<ApplyResult, ApplyError> {
    use mk_types::effect::CardEffect;
    use mk_types::modifier::{ModifierDuration, ModifierEffect, ModifierScope, TerrainOrAll};
    use mk_types::pending::{ChoiceResolution, PendingChoice};

    // Always grant Move 1
    state.players[player_idx].move_points += 1;

    // Avoid re-prompting for Lake access if this player already has Lake safe access this turn
    // (e.g. second execution of Secret Ways via Circlet of Proficiency).
    let lake_already_enabled = has_lake_safe_modifier(state, player_idx);

    // Check if player can afford Blue mana (token > die > crystal, including wild Gold when allowed).
    // When holding an Immediate Blue token, auto-pay Lake access with no decline escape hatch.
    if !lake_already_enabled {
        if state.players[player_idx].has_immediate_spend_mana()
            && crate::mana::can_pay_color_using_immediate_mana(state, player_idx, ManaColor::Blue)
        {
            if let Some(consumed_color) =
                crate::effect_queue::consume_blue_lake_mana(state, player_idx)
            {
                crate::card_play::check_mana_enhancement_trigger(
                    state,
                    player_idx,
                    consumed_color,
                );
                skills::push_skill_modifier(
                    state,
                    player_idx,
                    skill_id,
                    ModifierDuration::Turn,
                    ModifierScope::SelfScope,
                    ModifierEffect::TerrainCost {
                        terrain: TerrainOrAll::Specific(mk_types::enums::Terrain::Lake),
                        amount: 0,
                        minimum: 0,
                        replace_cost: Some(2),
                        coordinate: None,
                    },
                );
                skills::push_skill_modifier(
                    state,
                    player_idx,
                    skill_id,
                    ModifierDuration::Turn,
                    ModifierScope::SelfScope,
                    ModifierEffect::TerrainSafe {
                        terrain: TerrainOrAll::Specific(mk_types::enums::Terrain::Lake),
                    },
                );
            }
        } else if crate::effect_queue::can_pay_blue_lake_mana(state, player_idx) {
            // Present choice: Noop (decline) or Lake modifiers (pay blue mana)
            let options = vec![
                CardEffect::Noop,
                CardEffect::Compound {
                    effects: vec![
                        CardEffect::ApplyModifier {
                            effect: ModifierEffect::TerrainCost {
                                terrain: TerrainOrAll::Specific(mk_types::enums::Terrain::Lake),
                                amount: 0,
                                minimum: 0,
                                replace_cost: Some(2),
                                coordinate: None,
                            },
                            duration: ModifierDuration::Turn,
                            scope: ModifierScope::SelfScope,
                        },
                        CardEffect::ApplyModifier {
                            effect: ModifierEffect::TerrainSafe {
                                terrain: TerrainOrAll::Specific(mk_types::enums::Terrain::Lake),
                            },
                            duration: ModifierDuration::Turn,
                            scope: ModifierScope::SelfScope,
                        },
                    ],
                },
            ];

            state.players[player_idx].pending.active =
                Some(ActivePending::Choice(PendingChoice {
                    card_id: None,
                    skill_id: Some(skill_id.clone()),
                    unit_instance_id: None,
                    options,
                    continuation: vec![],
                    movement_bonus_applied: false,
                    resolution: ChoiceResolution::SecretWaysLake,
                }));
        }
    }

    Ok(ApplyResult {
        needs_reenumeration: true,
        game_ended: false,
        events: Vec::new(),
    })
}


pub(crate) fn apply_regenerate(
    state: &mut GameState,
    player_idx: usize,
    skill_id: &SkillId,
    bonus_color: BasicManaColor,
    undo: Option<&mut UndoStack>,
) -> Result<ApplyResult, ApplyError> {
    use mk_types::pending::ChoiceResolution;

    if !state.players[player_idx]
        .hand
        .iter()
        .any(|c| c.as_str() == mk_data::cards::CARD_WOUND)
    {
        return Err(ApplyError::InternalError(
            "Regenerate: no wound in hand".into(),
        ));
    }

    let sources = regenerate_sources(state, player_idx);

    if sources.is_empty() {
        return Err(ApplyError::InternalError(
            "Regenerate: no mana available".into(),
        ));
    }

    if sources.len() == 1 {
        // Auto-consume the single option
        execute_regenerate(state, player_idx, &sources[0], bonus_color, undo)?;
    } else {
        // Multiple options: set pending choice
        super::set_skill_placeholder_choice(
            state,
            player_idx,
            skill_id,
            sources.len(),
            ChoiceResolution::RegenerateMana {
                sources,
                bonus_color,
            },
        );
    }

    Ok(ApplyResult {
        needs_reenumeration: true,
        game_ended: false,
        events: Vec::new(),
    })
}


/// Every distinct mana source Regenerate may spend: tokens, crystals and usable
/// Source dice of any color allowed right now. Black needs night rules and Gold
/// needs day rules (Regenerate S2, Mana S3); depleted dice never pay.
pub(crate) fn regenerate_sources(
    state: &GameState,
    player_idx: usize,
) -> Vec<mk_types::pending::RegenerateManaSource> {
    use mk_types::pending::RegenerateManaSource;

    let player = &state.players[player_idx];
    let immediate_only = player.has_immediate_spend_mana();
    let mut sources: Vec<RegenerateManaSource> = Vec::new();

    // Deduplicate tokens and active endless mana by color
    let mut seen_token = [false; 6]; // R, B, G, W, Gold, Black
    if !immediate_only {
        for color in ALL_MANA_COLORS {
            if crate::mana::is_mana_color_allowed(state, player_idx, color)
                && crate::mana::has_endless_mana(state, player_idx, color)
            {
                if let Some(i) = mana_color_to_index(color) {
                    if !seen_token[i] {
                        seen_token[i] = true;
                        sources.push(RegenerateManaSource::Token(color));
                    }
                }
            }
        }
    }
    for token in &player.pure_mana {
        if immediate_only && !token.is_immediate_spend() {
            continue;
        }
        if !crate::mana::is_mana_color_allowed(state, player_idx, token.color) {
            continue;
        }
        if let Some(i) = mana_color_to_index(token.color) {
            if !seen_token[i] {
                seen_token[i] = true;
                sources.push(RegenerateManaSource::Token(token.color));
            }
        }
    }

    if immediate_only {
        return sources;
    }

    // Crystals (basic colors only)
    for (color, count) in [
        (BasicManaColor::Red, player.crystals.red),
        (BasicManaColor::Blue, player.crystals.blue),
        (BasicManaColor::Green, player.crystals.green),
        (BasicManaColor::White, player.crystals.white),
    ] {
        if count > 0 {
            sources.push(RegenerateManaSource::Crystal(color));
        }
    }

    // Source dice
    let mut seen_die = [false; 6];
    for die in crate::mana::usable_source_dice(state, player_idx) {
        if let Some(i) = mana_color_to_index(die.color) {
            if !seen_die[i] {
                seen_die[i] = true;
                sources.push(RegenerateManaSource::SourceDie(die.color));
            }
        }
    }

    sources
}

pub(crate) fn mana_color_to_index(color: ManaColor) -> Option<usize> {
    match color {
        ManaColor::Red => Some(0),
        ManaColor::Blue => Some(1),
        ManaColor::Green => Some(2),
        ManaColor::White => Some(3),
        ManaColor::Gold => Some(4),
        ManaColor::Black => Some(5),
    }
}


/// Execute the regenerate effect: consume the specific mana source, remove wound, conditionally draw.
pub(crate) fn execute_regenerate(
    state: &mut GameState,
    player_idx: usize,
    source: &mk_types::pending::RegenerateManaSource,
    bonus_color: BasicManaColor,
    mut undo: Option<&mut UndoStack>,
) -> Result<(), ApplyError> {
    use mk_types::pending::RegenerateManaSource;

    let mana_color = match source {
        RegenerateManaSource::Token(c) | RegenerateManaSource::SourceDie(c) => *c,
        RegenerateManaSource::Crystal(b) => ManaColor::from(*b),
    };

    match source {
        RegenerateManaSource::Token(color) => {
            if !crate::mana::is_mana_color_allowed(state, player_idx, *color) {
                return Err(ApplyError::InternalError(
                    "Regenerate: chosen token color can't be used now".into(),
                ));
            }
            let immediate_pos = crate::mana::find_preferred_token_index(
                &state.players[player_idx].pure_mana,
                *color,
                |_, t| t.is_immediate_spend(),
            );
            if let Some(pos) = immediate_pos {
                state.players[player_idx].pure_mana.remove(pos);
            } else if !crate::mana::has_endless_mana(state, player_idx, *color) {
                let player = &mut state.players[player_idx];
                if let Some(pos) =
                    crate::mana::find_preferred_token_index(&player.pure_mana, *color, |_, _| true)
                {
                    player.pure_mana.remove(pos);
                } else {
                    return Err(ApplyError::InternalError(
                        "Regenerate: chosen token not available".into(),
                    ));
                }
            }
        }
        RegenerateManaSource::Crystal(basic) => {
            let player = &mut state.players[player_idx];
            let crystal_count = match basic {
                BasicManaColor::Red => &mut player.crystals.red,
                BasicManaColor::Blue => &mut player.crystals.blue,
                BasicManaColor::Green => &mut player.crystals.green,
                BasicManaColor::White => &mut player.crystals.white,
            };
            if *crystal_count > 0 {
                *crystal_count -= 1;
                match basic {
                    BasicManaColor::Red => player.spent_crystals_this_turn.red += 1,
                    BasicManaColor::Blue => player.spent_crystals_this_turn.blue += 1,
                    BasicManaColor::Green => player.spent_crystals_this_turn.green += 1,
                    BasicManaColor::White => player.spent_crystals_this_turn.white += 1,
                }
            } else {
                return Err(ApplyError::InternalError(
                    "Regenerate: chosen crystal not available".into(),
                ));
            }
        }
        RegenerateManaSource::SourceDie(color) => {
            if !crate::mana::spend_usable_die_face(state, player_idx, *color) {
                return Err(ApplyError::InternalError(
                    "Regenerate: chosen source die not available".into(),
                ));
            }
        }
    }

    crate::card_play::check_mana_enhancement_trigger(state, player_idx, mana_color);
    // Regenerate's mana cost is untyped: basic colors trigger matching Mana Curse,
    // while Gold/Black do not substitute for a specific basic color.
    if let Some(basic) = mana_color.to_basic() {
        crate::mana::check_mana_curse_trigger(state, player_idx, &[basic], undo.as_deref_mut());
    }

    // Remove first wound from hand
    let player = &mut state.players[player_idx];
    if let Some(pos) = player.hand.iter().position(|c| c.as_str() == CARD_WOUND) {
        player.hand.remove(pos);
        state.wound_pile_count = Some(state.wound_pile_count.unwrap_or(0) + 1);
    }

    // Check bonus draw: mana color matches bonus_color OR strictly lowest fame.
    // Gold (when allowed or under GoldAsAnyColor) and Black Source dice under
    // BlackAsAnyColor stand in for the bonus color; Black tokens never do.
    let is_bonus_color = mana_color == ManaColor::Gold
        || mana_color.to_basic() == Some(bonus_color)
        || (matches!(source, RegenerateManaSource::SourceDie(ManaColor::Black))
            && crate::mana::is_black_die_wild(state, player_idx));
    let is_lowest = has_strictly_lowest_fame(state, player_idx);

    if is_bonus_color || is_lowest {
        let player = &mut state.players[player_idx];
        if !player.deck.is_empty() {
            let card = player.deck.remove(0);
            player.hand.push(card);
            if let Some(stack) = undo {
                stack.set_checkpoint();
            }
        }
    }

    Ok(())
}


/// Check if a player has strictly the lowest fame among all active (non-eliminated) players.
/// With 1 or fewer active players: always false.
pub(crate) fn has_strictly_lowest_fame(state: &GameState, player_idx: usize) -> bool {
    if crate::end_turn::active_player_count(state) <= 1 {
        return false;
    }
    if state.players[player_idx]
        .flags
        .contains(PlayerFlags::ELIMINATED)
    {
        return false;
    }
    let my_fame = state.players[player_idx].fame;
    state.players.iter().enumerate().all(|(i, p)| {
        i == player_idx || p.flags.contains(PlayerFlags::ELIMINATED) || p.fame > my_fame
    })
}


pub(crate) fn apply_dueling(
    state: &mut GameState,
    player_idx: usize,
    skill_id: &SkillId,
) -> Result<ApplyResult, ApplyError> {
    use mk_types::pending::ChoiceResolution;

    if let Some(pvp) = state.pvp_combat.as_deref() {
        if pvp.sub_phase != PvpSubPhase::Block || pvp.pending_attack.is_none() {
            return Err(ApplyError::InternalError(
                "Dueling: only legal during PvP Block".into(),
            ));
        }
        let opp_idx = crate::pvp::pvp_opponent_idx(pvp, player_idx).ok_or_else(|| {
            ApplyError::InternalError("Dueling: player not in PvP combat".into())
        })?;
        let target_id = state.players[opp_idx].id.as_str().to_string();
        let accumulator = &mut state.players[player_idx].combat_accumulator;
        accumulator.block += 1;
        accumulator.block_elements.physical += 1;
        apply_dueling_target(state, player_idx, skill_id, &target_id);
        return Ok(ApplyResult {
            needs_reenumeration: true,
            game_ended: false,
            events: Vec::new(),
        });
    }

    let combat = state
        .combat
        .as_ref()
        .ok_or_else(|| ApplyError::InternalError("Dueling: not in combat".into()))?;

    // Filter eligible enemies: assigned to player, alive, and attacks not skipped
    let player_id = &state.players[player_idx].id;
    let eligible: Vec<String> = combat
        .enemies
        .iter()
        .filter(|e| {
            combat_resolution::is_eligible_dueling_target(
                combat,
                e,
                player_id,
                &state.active_modifiers,
            )
        })
        .map(|e| e.instance_id.as_str().to_string())
        .collect();

    if eligible.is_empty() {
        return Err(ApplyError::InternalError(
            "Dueling: no eligible enemies".into(),
        ));
    }

    // Grant Block 1 Physical
    let accumulator = &mut state.players[player_idx].combat_accumulator;
    accumulator.block += 1;
    accumulator.block_elements.physical += 1;

    if eligible.len() == 1 {
        // Auto-target the single enemy
        apply_dueling_target(state, player_idx, skill_id, &eligible[0]);
    } else {
        // Multiple targets: set pending choice
        super::set_skill_placeholder_choice(
            state,
            player_idx,
            skill_id,
            eligible.len(),
            ChoiceResolution::DuelingTarget {
                eligible_enemy_ids: eligible,
            },
        );
    }

    Ok(ApplyResult {
        needs_reenumeration: true,
        game_ended: false,
        events: Vec::new(),
    })
}


/// Apply the DuelingTarget modifier for a chosen enemy (public wrapper for effect_queue).
pub(crate) fn apply_dueling_target_pub(
    state: &mut GameState,
    player_idx: usize,
    skill_id: &SkillId,
    enemy_instance_id: &str,
) {
    apply_dueling_target(state, player_idx, skill_id, enemy_instance_id);
}


/// Apply the DuelingTarget modifier for a chosen enemy.
pub(crate) fn apply_dueling_target(
    state: &mut GameState,
    player_idx: usize,
    skill_id: &SkillId,
    enemy_instance_id: &str,
) {
    skills::push_skill_modifier(
        state,
        player_idx,
        skill_id,
        mk_types::modifier::ModifierDuration::Combat,
        mk_types::modifier::ModifierScope::SelfScope,
        mk_types::modifier::ModifierEffect::DuelingTarget {
            enemy_instance_id: enemy_instance_id.to_string(),
            attack_applied: false,
            unit_involved: false,
        },
    );
}


/// Apply the dueling attack bonus at Block→Attack transition.
/// Called from apply_end_combat_phase when transitioning to Attack phase.
pub(crate) fn apply_dueling_attack_bonus(
    state: &mut GameState,
    player_idx: usize,
) {
    let player_id = state.players[player_idx].id.clone();
    let mut targets_to_apply: Vec<(usize, String)> = Vec::new();
    for (idx, m) in state.active_modifiers.iter().enumerate() {
        if crate::modifiers::modifier_applies_to_player(m, &player_id) {
            if let mk_types::modifier::ModifierEffect::DuelingTarget {
                enemy_instance_id,
                attack_applied: false,
                ..
            } = &m.effect
            {
                targets_to_apply.push((idx, enemy_instance_id.clone()));
            }
        }
    }

    for (idx, target_id) in targets_to_apply {
        if state.pvp_combat.is_some() {
            if let mk_types::modifier::ModifierEffect::DuelingTarget {
                ref mut attack_applied,
                ..
            } = state.active_modifiers[idx].effect
            {
                *attack_applied = true;
            }
            crate::combat::apply_attack_with_modifiers(
                state,
                player_idx,
                1,
                CombatType::Melee,
                Element::Physical,
            );
            continue;
        }
        let target_alive = state
            .combat
            .as_ref()
            .map(|c| {
                c.enemies
                    .iter()
                    .any(|e| e.instance_id.as_str() == target_id && !e.is_defeated)
            })
            .unwrap_or(false);

        if !target_alive {
            continue;
        }

        if let mk_types::modifier::ModifierEffect::DuelingTarget {
            ref mut attack_applied,
            ..
        } = state.active_modifiers[idx].effect
        {
            *attack_applied = true;
        }

        // Grant Attack 1 Physical bound to the targeted enemy
        let Some(combat) = state.combat.as_deref_mut() else {
            return;
        };
        let entry = combat
            .per_enemy_attack
            .entry(target_id)
            .or_default();
        entry.normal += 1;
        entry.normal_elements.physical += 1;
    }
}


/// Resolve dueling fame bonus at combat end.
/// Returns the fame gained (1 per qualifying DuelingTarget modifier).
pub(crate) fn resolve_dueling_fame_bonus(
    state: &mut GameState,
    player_idx: usize,
) -> u32 {
    if state
        .combat
        .as_ref()
        .is_some_and(|c| c.combat_context == mk_types::enums::CombatContext::GhostlyAttack)
    {
        return 0;
    }
    let player_id = &state.players[player_idx].id;

    let targets: Vec<(String, bool)> = crate::modifiers::modifiers_for(
        &state.active_modifiers,
        crate::modifiers::ModifierTarget::Player(player_id),
    )
    .filter_map(|m| match &m.effect {
        mk_types::modifier::ModifierEffect::DuelingTarget {
            enemy_instance_id,
            unit_involved,
            ..
        } => Some((enemy_instance_id.clone(), *unit_involved)),
        _ => None,
    })
    .collect();

    let mut fame_gained = 0;
    for (target_id, unit_involved) in targets {
        let target_defeated = state
            .combat
            .as_ref()
            .map(|c| {
                c.enemies
                    .iter()
                    .any(|e| e.instance_id.as_str() == target_id && e.is_defeated)
            })
            .unwrap_or(false);

        if target_defeated && !unit_involved {
            fame_gained += 1;
        }
    }

    crate::fame::award_fame(state, player_idx, fame_gained)
}


/// Mark unit involvement on matching `DuelingTarget` modifiers owned by `player_idx`.
///
/// When `target_enemy_id` is `Some(enemy_id)` (e.g. damage assignment or Banner of Fear),
/// only modifiers targeting that enemy are marked. When `None` (e.g. pooled unit combat
/// abilities), all Dueling targets owned by the player are marked.
pub(crate) fn mark_dueling_unit_involvement(
    state: &mut GameState,
    player_idx: usize,
    target_enemy_id: Option<&str>,
) {
    let player_id = &state.players[player_idx].id;
    for m in &mut state.active_modifiers {
        if crate::modifiers::modifier_applies_to_player(m, player_id) {
            if let mk_types::modifier::ModifierEffect::DuelingTarget {
                ref enemy_instance_id,
                ref mut unit_involved,
                ..
            } = m.effect
            {
                if target_enemy_id.is_none_or(|id| enemy_instance_id == id) {
                    *unit_involved = true;
                }
            }
        }
    }
}


// =============================================================================
// Invocation skill handler
// =============================================================================

/// Fast check for whether the player could potentially activate Polarization right now
/// (used only as an O(1) pre-filter before simulating disallowed colors like Day Black).
fn can_activate_polarization_now(state: &GameState, player_idx: usize) -> bool {
    let player = &state.players[player_idx];
    !player
        .flags
        .contains(PlayerFlags::IS_OUT_OF_TURN_LIMITED_COMBAT)
        && player
            .skills
            .iter()
            .any(|s| s.as_str() == mk_data::skills::SKILL_ARYTHEA_POLARIZATION)
        && !player
            .skill_flip_state
            .flipped_skills
            .iter()
            .any(|s| s.as_str() == mk_data::skills::SKILL_ARYTHEA_POLARIZATION)
        && !player
            .skill_cooldowns
            .used_this_turn
            .iter()
            .any(|s| s.as_str() == mk_data::skills::SKILL_ARYTHEA_POLARIZATION)
}

/// Compute immediately spendable `(card_id, mana_color)` options for Arythea's Invocation.
///
/// WHY: Reuses the real `enumerate_legal_actions` immediate-spend window via a single
/// cloned `GameState` mutated & restored in place across candidates, guaranteeing 100%
/// parity across Normal, PvE/PvP combat, Coop/Volkare pre-move, and Maze contexts
/// without duplicating playability/domination rules or risking empty-`UndoStack` deadlocks.
fn invocation_options_internal(
    state: &GameState,
    player_idx: usize,
    excluded_hand_index: Option<usize>,
    short_circuit: bool,
) -> Vec<mk_types::pending::InvocationOption> {
    use mk_types::pending::InvocationOption;

    let player = &state.players[player_idx];
    if player.has_immediate_spend_mana() {
        return Vec::new();
    }

    let polarization_ready = can_activate_polarization_now(state, player_idx);

    // Build deduplicated raw candidates (skipping excluded_hand_index and O(1)-unusable colors).
    let mut seen_card_ids: Vec<&CardId> = Vec::new();
    let mut candidates: Vec<InvocationOption> = Vec::new();

    for (idx, card_id) in player.hand.iter().enumerate() {
        if excluded_hand_index == Some(idx) || seen_card_ids.contains(&card_id) {
            continue;
        }
        seen_card_ids.push(card_id);
        let is_wound = card_id.as_str() == CARD_WOUND;
        let colors = if is_wound {
            [ManaColor::Red, ManaColor::Black]
        } else {
            [ManaColor::White, ManaColor::Green]
        };
        for mana_color in colors {
            if !crate::mana::is_mana_color_allowed(state, player_idx, mana_color)
                && !polarization_ready
            {
                continue;
            }
            candidates.push(InvocationOption {
                card_id: card_id.clone(),
                is_wound,
                mana_color,
            });
        }
    }

    if candidates.is_empty() {
        return Vec::new();
    }

    let mut sim = state.clone();
    sim.players[player_idx].pending.active = None;
    if let Some(excluded) = excluded_hand_index {
        if excluded < sim.players[player_idx].hand.len() {
            sim.players[player_idx].hand.remove(excluded);
        }
    }
    let orig_flags = sim.players[player_idx].flags;

    let mut valid = Vec::new();
    for opt in candidates {
        let Some(pos) = sim.players[player_idx]
            .hand
            .iter()
            .position(|c| *c == opt.card_id)
        else {
            continue;
        };
        let removed = sim.players[player_idx].hand.remove(pos);
        sim.players[player_idx]
            .flags
            .insert(PlayerFlags::DISCARDED_CARD_THIS_TURN);
        sim.players[player_idx].pure_mana.push(ManaToken {
            color: opt.mana_color,
            source: ManaTokenSource::Immediate,
            cannot_power_spells: false,
        });

        let has_spend = !crate::legal_actions::enumerate_legal_actions(&sim, player_idx)
            .actions
            .is_empty();

        sim.players[player_idx].pure_mana.pop();
        sim.players[player_idx].flags = orig_flags;
        sim.players[player_idx].hand.insert(pos, removed);

        if has_spend {
            valid.push(opt);
            if short_circuit {
                break;
            }
        }
    }

    valid
}

/// Whether Arythea's Invocation has at least one immediately spendable discard option.
pub(crate) fn has_invocation_options(
    state: &GameState,
    player_idx: usize,
    excluded_hand_index: Option<usize>,
) -> bool {
    !invocation_options_internal(state, player_idx, excluded_hand_index, true).is_empty()
}

/// Immediately spendable discard options for Arythea's Invocation.
pub(crate) fn invocation_options(
    state: &GameState,
    player_idx: usize,
) -> Vec<mk_types::pending::InvocationOption> {
    invocation_options_internal(state, player_idx, None, false)
}

pub(crate) fn apply_invocation(
    state: &mut GameState,
    player_idx: usize,
    skill_id: &SkillId,
) -> Result<ApplyResult, ApplyError> {
    let options = invocation_options(state, player_idx);
    apply_invocation_with_options(state, player_idx, skill_id, options)
}

pub(crate) fn apply_invocation_with_options(
    state: &mut GameState,
    player_idx: usize,
    skill_id: &SkillId,
    options: Vec<mk_types::pending::InvocationOption>,
) -> Result<ApplyResult, ApplyError> {
    use mk_types::pending::ChoiceResolution;

    if options.is_empty() {
        return Err(ApplyError::InternalError(
            "Invocation: no immediately spendable mana options".into(),
        ));
    }

    if options.len() == 1 {
        execute_invocation(state, player_idx, &options[0]);
    } else {
        super::set_skill_placeholder_choice(
            state,
            player_idx,
            skill_id,
            options.len(),
            ChoiceResolution::InvocationDiscard { options },
        );
    }

    Ok(ApplyResult {
        needs_reenumeration: true,
        game_ended: false,
        events: Vec::new(),
    })
}


/// Execute invocation: discard card, gain an immediate-spend mana token.
pub(crate) fn execute_invocation(
    state: &mut GameState,
    player_idx: usize,
    opt: &mk_types::pending::InvocationOption,
) {
    let player = &mut state.players[player_idx];

    // Remove first matching card from hand; bail out if missing so no mana is conjured.
    let Some(pos) = player.hand.iter().position(|c| *c == opt.card_id) else {
        return;
    };
    player.hand.remove(pos);
    player.discard.push(opt.card_id.clone());
    player
        .flags
        .insert(PlayerFlags::DISCARDED_CARD_THIS_TURN);

    // Gain immediate-spend mana token
    player.pure_mana.push(ManaToken {
        color: opt.mana_color,
        source: ManaTokenSource::Immediate,
        cannot_power_spells: false,
    });
}


// =============================================================================
// Polarization skill handler
// =============================================================================

fn opposite_basic_mana(c: ManaColor) -> Option<ManaColor> {
    match c {
        ManaColor::Red => Some(ManaColor::Blue),
        ManaColor::Blue => Some(ManaColor::Red),
        ManaColor::Green => Some(ManaColor::White),
        ManaColor::White => Some(ManaColor::Green),
        _ => None,
    }
}

/// Polarization conversions when the player holds an `Immediate` mana token:
/// only the `Immediate` token may be converted, `Immediate` is preserved on the
/// output token, and the converted color must have a non-Polarization immediate spend
/// (1-ply check with Polarization marked used to bound recursion to depth 1).
fn polarization_options_for_immediate(
    state: &GameState,
    player_idx: usize,
    short_circuit: bool,
) -> Vec<mk_types::pending::PolarizationOption> {
    use mk_types::pending::{PolarizationOption, PolarizationSourceType};

    let is_day = !crate::mana::is_night_mana_rules(state, player_idx);
    let player = &state.players[player_idx];
    let mut raw: Vec<PolarizationOption> = Vec::new();
    let mut seen = std::collections::BTreeSet::new();

    for (idx, token) in player.pure_mana.iter().enumerate() {
        if !token.is_immediate_spend() {
            continue;
        }
        if let Some(target) = opposite_basic_mana(token.color) {
            let key = (token.color, target, token.cannot_power_spells);
            if seen.insert(key) {
                raw.push(PolarizationOption {
                    source_type: PolarizationSourceType::Token,
                    source_color: token.color,
                    target_color: target,
                    cannot_power_spells: token.cannot_power_spells,
                    is_immediate_spend: true,
                    token_index: Some(idx),
                    die_id: None,
                });
            }
        }
        if token.color == ManaColor::Black && is_day {
            for target in [ManaColor::Red, ManaColor::Blue, ManaColor::Green, ManaColor::White] {
                let key = (ManaColor::Black, target, true);
                if seen.insert(key) {
                    raw.push(PolarizationOption {
                        source_type: PolarizationSourceType::Token,
                        source_color: ManaColor::Black,
                        target_color: target,
                        cannot_power_spells: true,
                        is_immediate_spend: true,
                        token_index: Some(idx),
                        die_id: None,
                    });
                }
            }
        }
        if token.color == ManaColor::Gold && !is_day {
            let key = (ManaColor::Gold, ManaColor::Black, token.cannot_power_spells);
            if seen.insert(key) {
                raw.push(PolarizationOption {
                    source_type: PolarizationSourceType::Token,
                    source_color: ManaColor::Gold,
                    target_color: ManaColor::Black,
                    cannot_power_spells: token.cannot_power_spells,
                    is_immediate_spend: true,
                    token_index: Some(idx),
                    die_id: None,
                });
            }
        }
    }

    if raw.is_empty() {
        return Vec::new();
    }

    let mut pol_sim = state.clone();
    pol_sim.players[player_idx].pending.active = None;
    let pol_id = SkillId::from(mk_data::skills::SKILL_ARYTHEA_POLARIZATION);
    if !pol_sim.players[player_idx]
        .skill_cooldowns
        .used_this_turn
        .contains(&pol_id)
    {
        pol_sim.players[player_idx]
            .skill_cooldowns
            .used_this_turn
            .push(pol_id);
    }

    let mut valid = Vec::new();
    for opt in raw {
        let Some(idx) = opt.token_index else {
            continue;
        };
        if idx >= pol_sim.players[player_idx].pure_mana.len() {
            continue;
        }
        let original = pol_sim.players[player_idx].pure_mana[idx].clone();
        pol_sim.players[player_idx].pure_mana[idx] = ManaToken {
            color: opt.target_color,
            source: ManaTokenSource::Immediate,
            cannot_power_spells: opt.cannot_power_spells,
        };
        let has_spend = !crate::legal_actions::enumerate_legal_actions(&pol_sim, player_idx)
            .actions
            .is_empty();
        pol_sim.players[player_idx].pure_mana[idx] = original;

        if has_spend {
            valid.push(opt);
            if short_circuit {
                break;
            }
        }
    }

    valid
}

fn polarization_source_dice(
    state: &GameState,
    player_idx: usize,
    is_day: bool,
) -> impl Iterator<Item = &SourceDie> {
    crate::mana::spendable_source_dice(
        state,
        player_idx,
        crate::mana::source_dice_budget(state, player_idx),
    )
    .filter(move |die| {
        !die.is_depleted
            || (die.color == ManaColor::Black && is_day)
            || (die.color == ManaColor::Gold && !is_day)
    })
}

pub(crate) fn apply_polarization(
    state: &mut GameState,
    player_idx: usize,
    skill_id: &SkillId,
) -> Result<ApplyResult, ApplyError> {
    use mk_types::pending::{ChoiceResolution, PolarizationOption, PolarizationSourceType};

    if state.players[player_idx].has_immediate_spend_mana() {
        let options = polarization_options_for_immediate(state, player_idx, false);
        if options.is_empty() {
            return Err(ApplyError::InternalError(
                "Polarization: no conversion options available".into(),
            ));
        }
        if options.len() == 1 {
            if !execute_polarization(state, player_idx, &options[0]) {
                return Err(ApplyError::InternalError(
                    "Polarization token is unavailable".into(),
                ));
            }
        } else {
            super::set_skill_placeholder_choice(
                state,
                player_idx,
                skill_id,
                options.len(),
                ChoiceResolution::PolarizationConvert { options },
            );
        }
        return Ok(ApplyResult {
            needs_reenumeration: true,
            game_ended: false,
            events: Vec::new(),
        });
    }

    let is_day = !crate::mana::is_night_mana_rules(state, player_idx);

    let mut options: Vec<PolarizationOption> = Vec::new();
    let mut seen = std::collections::BTreeSet::new();

    // 1. Tokens
    let player = &state.players[player_idx];
    for (idx, token) in player.pure_mana.iter().enumerate() {
        let is_immediate_spend = token.is_immediate_spend();
        // Basic color → opposite
        if let Some(target) = opposite_basic_mana(token.color) {
            let key = (
                PolarizationSourceType::Token,
                token.color,
                target,
                token.cannot_power_spells,
                is_immediate_spend,
            );
            if seen.insert(key) {
                options.push(PolarizationOption {
                    source_type: PolarizationSourceType::Token,
                    source_color: token.color,
                    target_color: target,
                    cannot_power_spells: token.cannot_power_spells,
                    is_immediate_spend,
                    token_index: Some(idx),
                    die_id: None,
                });
            }
        }
        // Black (day) → any basic (cannot_power_spells)
        if token.color == ManaColor::Black && is_day {
            for target in &[ManaColor::Red, ManaColor::Blue, ManaColor::Green, ManaColor::White] {
                let key = (
                    PolarizationSourceType::Token,
                    ManaColor::Black,
                    *target,
                    true,
                    is_immediate_spend,
                );
                if seen.insert(key) {
                    options.push(PolarizationOption {
                        source_type: PolarizationSourceType::Token,
                        source_color: ManaColor::Black,
                        target_color: *target,
                        cannot_power_spells: true,
                        is_immediate_spend,
                        token_index: Some(idx),
                        die_id: None,
                    });
                }
            }
        }
        // Gold (night) → Black
        if token.color == ManaColor::Gold && !is_day {
            let key = (
                PolarizationSourceType::Token,
                ManaColor::Gold,
                ManaColor::Black,
                token.cannot_power_spells,
                is_immediate_spend,
            );
            if seen.insert(key) {
                options.push(PolarizationOption {
                    source_type: PolarizationSourceType::Token,
                    source_color: ManaColor::Gold,
                    target_color: ManaColor::Black,
                    cannot_power_spells: token.cannot_power_spells,
                    is_immediate_spend,
                    token_index: Some(idx),
                    die_id: None,
                });
            }
        }
    }

    // 2. Crystals
    for (basic, count) in [
        (BasicManaColor::Red, player.crystals.red),
        (BasicManaColor::Blue, player.crystals.blue),
        (BasicManaColor::Green, player.crystals.green),
        (BasicManaColor::White, player.crystals.white),
    ] {
        if count > 0 {
            let src = ManaColor::from(basic);
            if let Some(target) = opposite_basic_mana(src) {
                let key = (PolarizationSourceType::Crystal, src, target, false, false);
                if seen.insert(key) {
                    options.push(PolarizationOption {
                        source_type: PolarizationSourceType::Crystal,
                        source_color: src,
                        target_color: target,
                        cannot_power_spells: false,
                        is_immediate_spend: false,
                        token_index: None,
                        die_id: None,
                    });
                }
            }
        }
    }

    // 3. Source dice
    for die in polarization_source_dice(state, player_idx, is_day) {
        // Basic → opposite
        if let Some(target) = opposite_basic_mana(die.color) {
            let key = (PolarizationSourceType::Die, die.color, target, false, false);
            if seen.insert(key) {
                options.push(PolarizationOption {
                    source_type: PolarizationSourceType::Die,
                    source_color: die.color,
                    target_color: target,
                    cannot_power_spells: false,
                    is_immediate_spend: false,
                    token_index: None,
                    die_id: Some(die.id.clone()),
                });
            }
        }
        // Black (day) → any basic
        if die.color == ManaColor::Black && is_day {
            for target in &[ManaColor::Red, ManaColor::Blue, ManaColor::Green, ManaColor::White] {
                let key = (
                    PolarizationSourceType::Die,
                    ManaColor::Black,
                    *target,
                    true,
                    false,
                );
                if seen.insert(key) {
                    options.push(PolarizationOption {
                        source_type: PolarizationSourceType::Die,
                        source_color: ManaColor::Black,
                        target_color: *target,
                        cannot_power_spells: true,
                        is_immediate_spend: false,
                        token_index: None,
                        die_id: Some(die.id.clone()),
                    });
                }
            }
        }
        // Gold (night) → Black
        if die.color == ManaColor::Gold && !is_day {
            let key = (
                PolarizationSourceType::Die,
                ManaColor::Gold,
                ManaColor::Black,
                false,
                false,
            );
            if seen.insert(key) {
                options.push(PolarizationOption {
                    source_type: PolarizationSourceType::Die,
                    source_color: ManaColor::Gold,
                    target_color: ManaColor::Black,
                    cannot_power_spells: false,
                    is_immediate_spend: false,
                    token_index: None,
                    die_id: Some(die.id.clone()),
                });
            }
        }
    }

    if options.is_empty() {
        return Err(ApplyError::InternalError(
            "Polarization: no conversion options available".into(),
        ));
    }

    if options.len() == 1 {
        if !execute_polarization(state, player_idx, &options[0]) {
            return Err(ApplyError::InternalError("Polarization die is unavailable".into()));
        }
    } else {
        super::set_skill_placeholder_choice(
            state,
            player_idx,
            skill_id,
            options.len(),
            ChoiceResolution::PolarizationConvert { options },
        );
    }

    Ok(ApplyResult {
        needs_reenumeration: true,
        game_ended: false,
        events: Vec::new(),
    })
}


/// Execute polarization: consume source mana, gain target mana.
///
/// Polarization converts a mana source into a token of `opt.target_color` without
/// spending it yet, so `ManaCurse` does not trigger here — it triggers when the
/// converted `target_color` token is actually spent (matching Gold-as-wild semantics).
pub(crate) fn execute_polarization(
    state: &mut GameState,
    player_idx: usize,
    opt: &mk_types::pending::PolarizationOption,
) -> bool {
    use mk_types::pending::PolarizationSourceType;

    let is_day = !crate::mana::is_night_mana_rules(state, player_idx);

    match opt.source_type {
        PolarizationSourceType::Token => {
            // Remove the token at the given index (or first matching color + restriction)
            let player = &mut state.players[player_idx];
            if let Some(idx) = opt.token_index {
                if idx < player.pure_mana.len()
                    && player.pure_mana[idx].color == opt.source_color
                    && player.pure_mana[idx].is_immediate_spend() == opt.is_immediate_spend
                {
                    player.pure_mana.remove(idx);
                } else if let Some(pos) = player.pure_mana.iter().position(|t| {
                    t.color == opt.source_color
                        && t.is_immediate_spend() == opt.is_immediate_spend
                        && (opt.source_color == ManaColor::Black
                            || t.cannot_power_spells == opt.cannot_power_spells)
                }) {
                    player.pure_mana.remove(pos);
                } else if let Some(pos) = (!opt.is_immediate_spend).then(|| {
                    player
                        .pure_mana
                        .iter()
                        .position(|t| t.color == opt.source_color)
                }).flatten() {
                    player.pure_mana.remove(pos);
                } else {
                    return false;
                }
            } else {
                return false;
            }
        }
        PolarizationSourceType::Crystal => {
            let player = &mut state.players[player_idx];
            let Some(basic) = opt.source_color.to_basic() else {
                return false;
            };
            let crystal = match basic {
                BasicManaColor::Red => &mut player.crystals.red,
                BasicManaColor::Blue => &mut player.crystals.blue,
                BasicManaColor::Green => &mut player.crystals.green,
                BasicManaColor::White => &mut player.crystals.white,
            };
            if *crystal == 0 {
                return false;
            }
            *crystal -= 1;
            match basic {
                BasicManaColor::Red => player.spent_crystals_this_turn.red += 1,
                BasicManaColor::Blue => player.spent_crystals_this_turn.blue += 1,
                BasicManaColor::Green => player.spent_crystals_this_turn.green += 1,
                BasicManaColor::White => player.spent_crystals_this_turn.white += 1,
            }
        }
        PolarizationSourceType::Die => {
            let Some(die_id) = opt.die_id.as_ref().filter(|id| {
                polarization_source_dice(state, player_idx, is_day)
                    .any(|die| die.id == **id && die.color == opt.source_color)
            }) else {
                return false;
            };
            if !crate::mana::spend_source_die(state, player_idx, die_id.as_str()) {
                return false;
            }
        }
    }

    let source = if opt.is_immediate_spend {
        ManaTokenSource::Immediate
    } else {
        match opt.source_type {
            PolarizationSourceType::Crystal => ManaTokenSource::Crystal,
            PolarizationSourceType::Token | PolarizationSourceType::Die => ManaTokenSource::Effect,
        }
    };

    // Gain target mana token
    state.players[player_idx].pure_mana.push(ManaToken {
        color: opt.target_color,
        source,
        cannot_power_spells: opt.cannot_power_spells,
    });
    true
}


// =============================================================================
// Curse skill handler (3-step)
// =============================================================================

pub(crate) fn curse_eligible_enemies<'a>(
    state: &'a GameState,
    player_idx: usize,
    combat: &'a CombatState,
) -> impl Iterator<Item = &'a CombatEnemy> + 'a {
    let player_id = &state.players[player_idx].id;
    let is_ranged_siege = combat.phase == CombatPhase::RangedSiege;
    combat.enemies.iter().filter(move |e| {
        if e.is_defeated
            || e.is_volkare()
            || !combat_resolution::player_faces_enemy(combat, player_id.as_str(), e)
        {
            return false;
        }
        if !is_ranged_siege {
            return true;
        }
        crate::combat_resolution::enemy_definition(e).is_some_and(|def| {
            crate::combat_resolution::enemy_fortification(
                combat,
                e,
                def,
                &state.active_modifiers,
                Some(player_id),
            )
            .allows(CombatType::Ranged)
        })
    })
}

pub(crate) fn apply_curse(
    state: &mut GameState,
    player_idx: usize,
    skill_id: &SkillId,
) -> Result<ApplyResult, ApplyError> {
    use mk_types::pending::ChoiceResolution;

    let eligible: Vec<String> = if let Some(pvp) = state.pvp_combat.as_deref() {
        if pvp.phase == PvpCombatPhase::RangedSiege
            && crate::pvp::is_pvp_fortified_for_player(state, pvp, player_idx)
        {
            return Err(ApplyError::InternalError(
                "Curse: blocked by PvP fortification in RangedSiege".into(),
            ));
        }
        let opp_idx = crate::pvp::pvp_opponent_idx(pvp, player_idx).ok_or_else(|| {
            ApplyError::InternalError("Curse: player not in PvP combat".into())
        })?;
        state.players[opp_idx]
            .units
            .iter()
            .filter(|u| !u.wounded)
            .map(|u| u.instance_id.as_str().to_string())
            .collect()
    } else {
        let combat = state
            .combat
            .as_ref()
            .ok_or_else(|| ApplyError::InternalError("Curse: not in combat".into()))?;
        curse_eligible_enemies(state, player_idx, combat)
            .map(|e| e.instance_id.as_str().to_string())
            .collect()
    };

    if eligible.is_empty() {
        return Err(ApplyError::InternalError(
            "Curse: no eligible enemies".into(),
        ));
    }

    if eligible.len() == 1 {
        // Auto-target
        setup_curse_mode(state, player_idx, skill_id, &eligible[0]);
    } else {
        super::set_skill_placeholder_choice(
            state,
            player_idx,
            skill_id,
            eligible.len(),
            ChoiceResolution::CurseTarget {
                eligible_enemy_ids: eligible,
            },
        );
    }

    Ok(ApplyResult {
        needs_reenumeration: true,
        game_ended: false,
        events: Vec::new(),
    })
}


/// Set up the mode choice for Curse (Attack -1 or Armor -1).
pub(crate) fn setup_curse_mode(
    state: &mut GameState,
    player_idx: usize,
    skill_id: &SkillId,
    enemy_instance_id: &str,
) {
    use mk_types::pending::ChoiceResolution;

    if state.pvp_combat.is_some() {
        super::set_skill_placeholder_choice(
            state,
            player_idx,
            skill_id,
            2,
            ChoiceResolution::CurseMode {
                enemy_instance_id: enemy_instance_id.to_string(),
                has_arcane_immunity: false,
                has_multi_attack: false,
            },
        );
        return;
    }

    let Some(combat) = state.combat.as_deref() else {
        return;
    };
    let Some(enemy) = combat
        .enemies
        .iter()
        .find(|e| e.instance_id.as_str() == enemy_instance_id)
    else {
        return;
    };
    if enemy.is_volkare() {
        return;
    }

    let enemy_def = combat_resolution::enemy_definition(enemy);
    let has_ai = enemy_def
        .map(|d| d.abilities.contains(&EnemyAbilityType::ArcaneImmunity))
        .unwrap_or(false);
    let num_attacks = enemy_def
        .map(mk_data::enemies::attack_count)
        .unwrap_or(1);
    let has_multi_attack = num_attacks > 1;

    // Options: always Attack -1 (index 0), optionally Armor -1 (index 1, blocked by AI)
    let option_count = if has_ai { 1 } else { 2 };

    if option_count == 1 && !has_multi_attack {
        // Only Attack -1, single attack → auto-apply
        skills::push_enemy_attack_modifier(
            state,
            player_idx,
            skill_id,
            enemy_instance_id,
            -(CURSE_ATTACK_REDUCTION as i32),
            None,
        );
    } else {
        super::set_skill_placeholder_choice(
            state,
            player_idx,
            skill_id,
            option_count,
            ChoiceResolution::CurseMode {
                enemy_instance_id: enemy_instance_id.to_string(),
                has_arcane_immunity: has_ai,
                has_multi_attack,
            },
        );
    }
}


/// Execute curse mode choice.
pub(crate) fn execute_curse_mode(
    state: &mut GameState,
    player_idx: usize,
    skill_id: &SkillId,
    enemy_instance_id: &str,
    choice_index: usize,
) {
    if choice_index == 0 {
        // Attack -2
        super::resolve_enemy_attack_index_or_apply(
            state,
            player_idx,
            skill_id,
            enemy_instance_id,
            mk_types::pending::EnemyAttackIndexTarget::Curse,
            |state| {
                if state.pvp_combat.is_some() {
                    crate::pvp::adjust_pvp_unit_pending_attack(
                        state,
                        &mk_types::ids::UnitInstanceId::from(enemy_instance_id),
                        -(CURSE_ATTACK_REDUCTION as i32),
                        0,
                    );
                }
                skills::push_enemy_attack_modifier(
                    state,
                    player_idx,
                    skill_id,
                    enemy_instance_id,
                    -(CURSE_ATTACK_REDUCTION as i32),
                    None,
                );
            },
        );
    } else {
        // Armor -1 (choice_index == 1)
        skills::push_enemy_armor_modifier(
            state,
            player_idx,
            skill_id,
            enemy_instance_id,
            -(CURSE_ARMOR_REDUCTION as i32),
            1,
        );
    }
}


/// Execute curse attack index selection (multi-attack enemy).
pub(crate) fn execute_curse_attack_index(
    state: &mut GameState,
    player_idx: usize,
    skill_id: &SkillId,
    enemy_instance_id: &str,
    choice_index: usize,
) {
    skills::push_enemy_attack_modifier(
        state,
        player_idx,
        skill_id,
        enemy_instance_id,
        -(CURSE_ATTACK_REDUCTION as i32),
        Some(choice_index as u32),
    );
}


// =============================================================================
// Forked Lightning skill handler (iterative loop)
// =============================================================================

/// Eligible undefeated, non-Volkare enemies assigned to `player_id` for
/// Braevalar's Forked Lightning not yet included in `already_targeted`.
/// Shared across skill activation, execution, and `choice_description` so labels and indices never drift.
pub(crate) fn forked_lightning_eligible_enemies<'a>(
    combat: &'a CombatState,
    player_id: &'a str,
    already_targeted: &'a [String],
) -> impl Iterator<Item = &'a CombatEnemy> + 'a {
    combat.enemies.iter().filter(move |e| {
        !e.is_defeated
            && !e.is_volkare()
            && combat_resolution::player_faces_enemy(combat, player_id, e)
            && !already_targeted
                .iter()
                .any(|targeted| targeted.as_str() == e.instance_id.as_str())
    })
}

pub(crate) fn apply_forked_lightning(
    state: &mut GameState,
    player_idx: usize,
    skill_id: &SkillId,
) -> Result<ApplyResult, ApplyError> {
    use mk_types::pending::ChoiceResolution;

    if state.pvp_combat.is_some() {
        if crate::pvp::is_pvp_ranged_blocked(state, player_idx) {
            return Err(ApplyError::InternalError(
                "Forked Lightning: blocked by PvP fortification in RangedSiege".into(),
            ));
        }
        if let Some(options) = crate::effect_queue::bow_transformation_options(
            state,
            player_idx,
            1,
            CombatType::Ranged,
            Element::ColdFire,
        ) {
            state.players[player_idx].pending.active = Some(ActivePending::Choice(
                mk_types::pending::PendingChoice {
                    card_id: None,
                    skill_id: Some(skill_id.clone()),
                    unit_instance_id: None,
                    options,
                    continuation: Vec::new(),
                    movement_bonus_applied: false,
                    resolution: ChoiceResolution::Standard,
                },
            ));
        } else {
            crate::combat::apply_attack_with_modifiers(
                state,
                player_idx,
                1,
                CombatType::Ranged,
                Element::ColdFire,
            );
        }
        return Ok(ApplyResult {
            needs_reenumeration: true,
            game_ended: false,
            events: Vec::new(),
        });
    }

    let player_id = state.players[player_idx].id.as_str();
    let combat = state
        .combat
        .as_ref()
        .ok_or_else(|| ApplyError::InternalError("Forked Lightning: not in combat".into()))?;

    let eligible: Vec<String> = forked_lightning_eligible_enemies(combat, player_id, &[])
        .map(|e| e.instance_id.as_str().to_string())
        .collect();

    if eligible.is_empty() {
        return Err(ApplyError::InternalError(
            "Forked Lightning: no alive enemies".into(),
        ));
    }

    if eligible.len() == 1 {
        // Auto-target the single enemy
        apply_forked_lightning_hit(state, player_idx, &eligible[0]);
        // Only 1 enemy, can't pick more
    } else {
        // First pick: no "Done" option
        super::set_skill_placeholder_choice(
            state,
            player_idx,
            skill_id,
            eligible.len(),
            ChoiceResolution::ForkedLightningTarget {
                remaining: 3,
                already_targeted: vec![],
            },
        );
    }

    Ok(ApplyResult {
        needs_reenumeration: true,
        game_ended: false,
        events: Vec::new(),
    })
}


fn apply_forked_lightning_hit(
    state: &mut GameState,
    _player_idx: usize,
    enemy_instance_id: &str,
) {
    // +1 Ranged ColdFire Attack bound to the targeted enemy (FAQ S3)
    let Some(combat) = state.combat.as_deref_mut() else {
        return;
    };
    let entry = combat
        .per_enemy_attack
        .entry(enemy_instance_id.to_string())
        .or_default();
    entry.ranged += 1;
    entry.ranged_elements.cold_fire += 1;
}


/// Execute forked lightning target selection.
pub(crate) fn execute_forked_lightning_target(
    state: &mut GameState,
    player_idx: usize,
    skill_id: &SkillId,
    remaining: u32,
    already_targeted: &[String],
    choice_index: usize,
) {
    use mk_types::pending::ChoiceResolution;

    // Build eligible list (alive, non-Volkare, assigned to player, not already targeted)
    let player_id = state.players[player_idx].id.as_str();
    let eligible: Vec<String> = {
        let Some(combat) = state.combat.as_deref() else {
            return;
        };
        forked_lightning_eligible_enemies(combat, player_id, already_targeted)
            .map(|e| e.instance_id.as_str().to_string())
            .collect()
    };

    // If not first pick (remaining < 3), last option is "Done"
    let has_done = remaining < 3;

    // Check if "Done" was chosen
    if has_done && choice_index == eligible.len() {
        // "Done" chosen — no more targets
        return;
    }

    if choice_index >= eligible.len() {
        return;
    }

    // Apply the hit
    let target_id = eligible[choice_index].clone();
    apply_forked_lightning_hit(state, player_idx, &target_id);

    let mut new_targeted = already_targeted.to_vec();
    new_targeted.push(target_id);

    let new_remaining = remaining - 1;

    // Check if we can pick more
    let player_id = state.players[player_idx].id.as_str();
    let next_eligible: Vec<String> = {
        let Some(combat) = state.combat.as_deref() else {
            return;
        };
        forked_lightning_eligible_enemies(combat, player_id, &new_targeted)
            .map(|e| e.instance_id.as_str().to_string())
            .collect()
    };

    if new_remaining == 0 || next_eligible.is_empty() {
        // Done
        return;
    }

    // More picks available: present next choice with "Done" option at the end
    super::set_skill_placeholder_choice(
        state,
        player_idx,
        skill_id,
        next_eligible.len() + 1,
        ChoiceResolution::ForkedLightningTarget {
            remaining: new_remaining,
            already_targeted: new_targeted,
        },
    );
}


// =============================================================================
// Know Your Prey skill handler (2-step)
// =============================================================================

pub(crate) fn apply_know_your_prey(
    state: &mut GameState,
    player_idx: usize,
    skill_id: &SkillId,
) -> Result<ApplyResult, ApplyError> {
    use mk_types::pending::ChoiceResolution;

    let eligible: Vec<String> = if state.pvp_combat.is_some() {
        crate::pvp::pvp_know_your_prey_targets(state, player_idx)
    } else {
        let combat = state
            .combat
            .as_ref()
            .ok_or_else(|| ApplyError::InternalError("Know Your Prey: not in combat".into()))?;
        know_your_prey_targets(combat, state.players[player_idx].id.as_str())
            .map(|enemy| enemy.instance_id.to_string())
            .collect()
    };

    if eligible.is_empty() {
        return Err(ApplyError::InternalError(
            "Know Your Prey: no eligible enemies".into(),
        ));
    }

    if eligible.len() == 1 {
        setup_know_your_prey_options(state, player_idx, skill_id, &eligible[0]);
    } else {
        super::set_skill_placeholder_choice(
            state,
            player_idx,
            skill_id,
            eligible.len(),
            ChoiceResolution::KnowYourPreyTarget {
                eligible_enemy_ids: eligible,
            },
        );
    }

    Ok(ApplyResult {
        needs_reenumeration: true,
        game_ended: false,
        events: Vec::new(),
    })
}


/// Build options for Know Your Prey after target selection.
pub(crate) fn setup_know_your_prey_options(
    state: &mut GameState,
    player_idx: usize,
    skill_id: &SkillId,
    enemy_instance_id: &str,
) {
    use mk_types::pending::{ChoiceResolution, KnowYourPreyApplyOption};

    if let Some(pvp) = state.pvp_combat.as_deref() {
        let mut strip_options: Vec<KnowYourPreyApplyOption> = Vec::new();
        let (_, blocker_idx) = crate::pvp::pvp_attacker_and_blocker_idx(pvp);
        let in_block = pvp.sub_phase == PvpSubPhase::Block && player_idx == blocker_idx;
        let opp_idx = crate::pvp::pvp_opponent_idx(pvp, player_idx);
        let is_attack_target = opp_idx
            .is_some_and(|idx| state.players[idx].id.as_str() == enemy_instance_id);
        if is_attack_target {
            if in_block && pvp.phase == PvpCombatPhase::RangedSiege && !pvp.swiftness_removed {
                strip_options.push(KnowYourPreyApplyOption::NullifyAbility {
                    ability: EnemyAbilityType::Swift,
                });
            }
            if in_block {
                if let Some(pending) = pvp.pending_attack.as_ref() {
                    if pending.elements.fire > 0 {
                        add_element_conversions(&mut strip_options, Element::Fire, None);
                    }
                    if pending.elements.ice > 0 {
                        add_element_conversions(&mut strip_options, Element::Ice, None);
                    }
                    if pending.elements.cold_fire > 0 {
                        add_element_conversions(&mut strip_options, Element::ColdFire, None);
                    }
                }
            }
        } else if let Some(opp_idx) = opp_idx {
            if let Some(unit_idx) = state.players[opp_idx]
                .units
                .iter()
                .position(|u| u.instance_id.as_str() == enemy_instance_id && !u.wounded)
            {
                for r in combat_resolution::pvp_effective_unit_resistances(state, opp_idx, unit_idx)
                {
                    strip_options.push(KnowYourPreyApplyOption::RemoveResistance { element: r });
                }
            }
        }
        if strip_options.len() == 1 {
            execute_know_your_prey_option(
                state,
                player_idx,
                skill_id,
                enemy_instance_id,
                &strip_options[0],
            );
        } else if !strip_options.is_empty() {
            super::set_skill_placeholder_choice(
                state,
                player_idx,
                skill_id,
                strip_options.len(),
                ChoiceResolution::KnowYourPreyOption {
                    enemy_instance_id: enemy_instance_id.to_string(),
                    options: strip_options,
                },
            );
        }
        return;
    }

    let Some(combat) = state.combat.as_deref() else {
        return;
    };
    let Some(enemy) = combat
        .enemies
        .iter()
        .find(|e| e.instance_id.as_str() == enemy_instance_id)
    else {
        return;
    };
    let enemy_def = combat_resolution::enemy_definition(enemy);

    let mut strip_options: Vec<KnowYourPreyApplyOption> = Vec::new();

    if let Some(def) = enemy_def {
        for ability in KNOW_YOUR_PREY_ABILITIES {
            if combat_resolution::has_ability(def, ability)
                || def.attacks.is_some_and(|attacks| {
                    attacks.iter().any(|attack| attack.ability == Some(ability))
                })
            {
                strip_options.push(KnowYourPreyApplyOption::NullifyAbility { ability });
            }
        }

        // Resistances
        for r in def.resistances {
            strip_options.push(KnowYourPreyApplyOption::RemoveResistance {
                element: *r,
            });
        }

        if let Some(attacks) = def.attacks {
            for (index, attack) in attacks.iter().enumerate() {
                add_element_conversions(&mut strip_options, attack.element, Some(index));
            }
        } else {
            add_element_conversions(&mut strip_options, def.attack_element, None);
        }
    }

    if strip_options.len() == 1 {
        // Auto-apply
        execute_know_your_prey_option(
            state, player_idx, skill_id, enemy_instance_id, &strip_options[0],
        );
    } else if !strip_options.is_empty() {
        super::set_skill_placeholder_choice(
            state,
            player_idx,
            skill_id,
            strip_options.len(),
            ChoiceResolution::KnowYourPreyOption {
                enemy_instance_id: enemy_instance_id.to_string(),
                options: strip_options,
            },
        );
    }
}


fn add_element_conversions(
    options: &mut Vec<mk_types::pending::KnowYourPreyApplyOption>,
    from: Element,
    attack_index: Option<usize>,
) {
    use mk_types::pending::KnowYourPreyApplyOption;

    let conversions: &[Element] = match from {
        Element::Fire | Element::Ice => &[Element::Physical],
        Element::ColdFire => &[Element::Fire, Element::Ice],
        Element::Physical => &[],
    };
    options.extend(
        conversions
            .iter()
            .map(|&to| KnowYourPreyApplyOption::ConvertElement {
                from,
                to,
                attack_index,
            }),
    );
}

/// Execute Know Your Prey option: push modifier.
pub(crate) fn execute_know_your_prey_option(
    state: &mut GameState,
    player_idx: usize,
    skill_id: &SkillId,
    enemy_instance_id: &str,
    opt: &mk_types::pending::KnowYourPreyApplyOption,
) {
    use mk_types::pending::KnowYourPreyApplyOption;

    if state.pvp_combat.is_some() {
        match opt {
            KnowYourPreyApplyOption::NullifyAbility {
                ability: EnemyAbilityType::Swift,
            } => {
                crate::pvp::set_pvp_swiftness_removed(state);
                return;
            }
            KnowYourPreyApplyOption::ConvertElement { from, to, .. } => {
                crate::pvp::convert_pvp_pending_attack_element(state, *from, *to);
                return;
            }
            KnowYourPreyApplyOption::RemoveResistance { .. }
            | KnowYourPreyApplyOption::NullifyAbility { .. } => {}
        }
    }

    let effect = match opt {
        KnowYourPreyApplyOption::NullifyAbility { ability } => {
            mk_types::modifier::ModifierEffect::AbilityNullifier {
                ability: Some(*ability),
                ignore_arcane_immunity: false,
            }
        }
        KnowYourPreyApplyOption::RemoveResistance { element } => {
            match element {
                ResistanceElement::Physical => mk_types::modifier::ModifierEffect::RemovePhysicalResistance,
                ResistanceElement::Fire => mk_types::modifier::ModifierEffect::RemoveFireResistance,
                ResistanceElement::Ice => mk_types::modifier::ModifierEffect::RemoveIceResistance,
            }
        }
        KnowYourPreyApplyOption::ConvertElement { from, to, attack_index } => {
            mk_types::modifier::ModifierEffect::ConvertAttackElement {
                from_element: *from,
                to_element: *to,
                attack_index: *attack_index,
            }
        }
    };

    skills::push_skill_modifier(
        state,
        player_idx,
        skill_id,
        mk_types::modifier::ModifierDuration::Combat,
        mk_types::modifier::ModifierScope::OneEnemy {
            enemy_id: enemy_instance_id.to_string(),
        },
        effect,
    );
}


// =============================================================================
// Enemy helpers
// =============================================================================

const KNOW_YOUR_PREY_ABILITIES: [EnemyAbilityType; 9] = [
    EnemyAbilityType::Assassination,
    EnemyAbilityType::Brutal,
    EnemyAbilityType::Paralyze,
    EnemyAbilityType::Poison,
    EnemyAbilityType::Swift,
    EnemyAbilityType::Vampiric,
    EnemyAbilityType::Elusive,
    EnemyAbilityType::Fortified,
    EnemyAbilityType::Defend,
];

pub(crate) fn know_your_prey_targets<'a>(
    combat: &'a CombatState,
    player_id: &'a str,
) -> impl Iterator<Item = &'a CombatEnemy> {
    combat.enemies.iter().filter(move |enemy| {
        !enemy.is_defeated
            && !enemy.is_summoner_hidden
            && combat_resolution::is_targetable_by_player_effects(enemy)
            && combat_resolution::player_faces_enemy(combat, player_id, enemy)
            && combat_resolution::enemy_definition(enemy).is_some_and(|def| {
                !combat_resolution::has_ability(def, EnemyAbilityType::ArcaneImmunity)
                    && (!def.resistances.is_empty()
                        || def
                            .abilities
                            .iter()
                            .any(|ability| KNOW_YOUR_PREY_ABILITIES.contains(ability))
                        || def
                            .attacks
                            .map_or(def.attack_element != Element::Physical, |attacks| {
                                attacks.iter().any(|attack| {
                                    attack.element != Element::Physical
                                        || attack.ability.is_some_and(|ability| {
                                            KNOW_YOUR_PREY_ABILITIES.contains(&ability)
                                        })
                                })
                            }))
            })
    })
}




/// Short-circuit check for polarization options (used by enumeration gate).
pub(crate) fn has_polarization_options(state: &GameState, player_idx: usize) -> bool {
    let player = &state.players[player_idx];
    if player.has_immediate_spend_mana() {
        return !polarization_options_for_immediate(state, player_idx, true).is_empty();
    }
    let is_day = !crate::mana::is_night_mana_rules(state, player_idx);

    fn is_basic(c: ManaColor) -> bool {
        matches!(c, ManaColor::Red | ManaColor::Blue | ManaColor::Green | ManaColor::White)
    }

    // Check tokens
    for token in &player.pure_mana {
        if is_basic(token.color) { return true; }
        if token.color == ManaColor::Black && is_day { return true; }
        if token.color == ManaColor::Gold && !is_day { return true; }
    }

    // Check crystals
    if player.crystals.red > 0 || player.crystals.blue > 0
        || player.crystals.green > 0 || player.crystals.white > 0
    {
        return true;
    }

    // Check source dice
    for die in polarization_source_dice(state, player_idx, is_day) {
        if is_basic(die.color) { return true; }
        if die.color == ManaColor::Black && is_day { return true; }
        if die.color == ManaColor::Gold && !is_day { return true; }
    }

    false
}

