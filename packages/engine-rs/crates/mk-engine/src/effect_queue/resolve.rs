//! Single effect resolution dispatch and structural effect handlers.

use mk_types::effect::*;
use mk_types::enums::*;
use mk_types::ids::CardId;
use mk_types::modifier::RuleOverride;
use mk_types::pending::EffectMode;
use mk_types::state::*;

use super::ResolveResult;
use super::advanced_actions::*;
use super::mana_storm::{apply_mana_storm_basic, apply_mana_storm_powered};
use super::artifacts::*;
use super::call_to_arms::apply_call_to_arms;
use super::book_of_wisdom::apply_book_of_wisdom;
use super::atomic::*;
use super::blood_of_ancients::{apply_blood_of_ancients_basic, apply_blood_of_ancients_powered};
use super::conditions::{evaluate_condition, evaluate_scaling, is_resolvable_with_context};
use super::decompose::apply_decompose;
use super::discard_for_bonus::apply_discard_for_bonus;
use super::magic_talent::{apply_magic_talent_basic, apply_magic_talent_powered};
use super::mana_claim::apply_mana_claim;
use super::meditation::apply_meditation;
use super::multi_step::*;
use super::peaceful_moment::{apply_peaceful_moment_action, apply_peaceful_moment_convert};
use super::spells::*;
use super::spell_forge::{apply_spell_forge_basic, apply_spell_forge_powered};
use super::training::apply_training;
use super::tome_of_all_spells::apply_tome_of_all_spells;
use super::utils::scale_effect;

use crate::undo::UndoStack;

pub(super) fn resolve_one(
    state: &mut GameState,
    player_idx: usize,
    effect: &CardEffect,
    source_card_id: Option<&CardId>,
    movement_bonus_applied: &mut bool,
    undo: &mut Option<&mut UndoStack>,
) -> ResolveResult {
    match effect {
        // === Atomic effects ===
        CardEffect::GainMove { amount } => apply_gain_move(
            state,
            player_idx,
            *amount,
            source_card_id,
            movement_bonus_applied,
        ),
        CardEffect::GainInfluence { amount } => apply_gain_influence(state, player_idx, *amount),
        CardEffect::GainAttack {
            amount,
            combat_type,
            element,
        } => apply_gain_attack(
            state,
            player_idx,
            *amount,
            *combat_type,
            *element,
            source_card_id,
        ),
        CardEffect::GainBlock { amount, element } => {
            apply_gain_block(state, player_idx, *amount, *element, source_card_id)
        }
        CardEffect::GainHealing { amount } => apply_gain_healing(state, player_idx, *amount),
        CardEffect::GainMana { color, amount } => {
            apply_gain_mana(state, player_idx, *color, *amount)
        }
        CardEffect::DrawCards { count } => apply_draw_cards(state, player_idx, *count, undo),
        CardEffect::GainFame { amount } => {
            crate::fame::award_fame(state, player_idx, *amount);
            // TODO: level-up threshold check (Phase 3)
            ResolveResult::Applied
        }
        CardEffect::ChangeReputation { amount } => {
            change_reputation(&mut state.players[player_idx], *amount);
            ResolveResult::Applied
        }
        CardEffect::GainCrystal { color } => apply_gain_crystal(state, player_idx, *color),
        CardEffect::TakeWound => apply_take_wound(state, player_idx, undo),
        CardEffect::ThrowAwayWoundFromDiscard => {
            apply_throw_away_wound_from_discard(state, player_idx)
        }
        CardEffect::Noop => ResolveResult::Skipped,
        CardEffect::ScheduleEndTurn { effect } => {
            if let Some(source_card_id) = source_card_id {
                state.players[player_idx]
                    .scheduled_card_effects
                    .push(mk_types::effect::ScheduledCardEffect {
                        source_card_id: source_card_id.clone(),
                        effect: *effect,
                    });
                ResolveResult::Applied
            } else {
                ResolveResult::Skipped
            }
        }

        // === Multi-step / cost effects ===
        CardEffect::ConvertManaToCrystal => apply_convert_mana_to_crystal(state, player_idx),
        CardEffect::CardBoost { bonus } => apply_card_boost(state, player_idx, *bonus),
        CardEffect::ManaDrawPowered {
            dice_count,
            tokens_per_die,
        } => apply_mana_draw_powered(state, *dice_count, *tokens_per_die),
        CardEffect::DiscardCost {
            count,
            filter_wounds,
            wounds_only,
            then_effect,
        } => apply_discard_cost(state, player_idx, *count, *filter_wounds, *wounds_only, then_effect),
        CardEffect::ApplyModifier {
            effect,
            duration,
            scope,
        } => apply_modifier(state, player_idx, effect, duration, scope, source_card_id),
        CardEffect::HandLimitBonus { bonus } => {
            let player = &mut state.players[player_idx];
            player.meditation_hand_limit_bonus =
                player.meditation_hand_limit_bonus.saturating_add(*bonus);
            ResolveResult::Applied
        }
        CardEffect::ReadyUnit { max_level } => apply_ready_unit(state, player_idx, *max_level),
        CardEffect::HealUnit { max_level } => apply_heal_unit(state, player_idx, *max_level),
        CardEffect::DiscardForBonus {
            choice_options,
            bonus_per_card,
            max_discards,
            discard_filter,
        } => apply_discard_for_bonus(
            state,
            player_idx,
            choice_options,
            *bonus_per_card,
            *max_discards,
            *discard_filter,
            source_card_id,
        ),
        CardEffect::Decompose { mode } => apply_decompose(state, player_idx, *mode, source_card_id),
        CardEffect::DiscardForAttack {
            attacks_by_color,
            destination,
        } => apply_discard_for_attack(state, player_idx, attacks_by_color, *destination),
        CardEffect::DiscardCardsForAttack {
            attack_per_card,
            combat_type,
            element,
        } => apply_discard_cards_for_attack(
            state,
            player_idx,
            *attack_per_card,
            *combat_type,
            *element,
            source_card_id,
        ),
        CardEffect::PureMagic { amount } => apply_pure_magic(state, player_idx, *amount),
        CardEffect::AttackWithDefeatBonus {
            amount,
            combat_type,
            element,
            reputation_per_defeat,
            fame_per_defeat,
            armor_reduction_per_defeat,
        } => apply_attack_with_defeat_bonus(
            state,
            player_idx,
            AttackWithDefeatBonusParams {
                amount: *amount,
                combat_type: *combat_type,
                element: *element,
                reputation_per_defeat: *reputation_per_defeat,
                fame_per_defeat: *fame_per_defeat,
                armor_reduction_per_defeat: *armor_reduction_per_defeat,
            },
            source_card_id,
        ),

        // === Structural effects ===
        CardEffect::Compound { effects } => ResolveResult::Decomposed(effects.clone()),
        CardEffect::Choice { options } => resolve_choice(state, player_idx, options, source_card_id),
        CardEffect::Conditional {
            condition,
            then_effect,
            else_effect,
        } => resolve_conditional(state, player_idx, condition, then_effect, else_effect),
        CardEffect::Scaling {
            factor,
            base_effect,
            bonus_per_count,
            maximum,
        } => resolve_scaling(state, player_idx, factor, base_effect, *bonus_per_count, *maximum),

        // === Combat targeting ===
        CardEffect::SelectCombatEnemy { template } => {
            resolve_select_combat_enemy(state, player_idx, template, source_card_id, undo)
        }
        CardEffect::SkipBlockAndDamage => {
            let events = crate::pvp::cancel_current_pvp_attack(state);
            if events.is_empty() {
                ResolveResult::Skipped
            } else {
                state.event_buffer.extend(events);
                if let Some(stack) = undo.as_mut() {
                    stack.set_checkpoint();
                }
                ResolveResult::Applied
            }
        }

        // === Healing spells ===
        CardEffect::Cure { amount } => resolve_cure(state, player_idx, *amount, undo),
        CardEffect::Disease => resolve_disease(state, player_idx),

        // === Spell effects ===
        CardEffect::EnergyFlow { heal } => apply_energy_flow(state, player_idx, *heal),
        CardEffect::ManaBolt { base_value } => apply_mana_bolt(state, player_idx, *base_value),
        CardEffect::DiscardForCrystal { optional } => {
            apply_discard_for_crystal(state, player_idx, *optional)
        }
        CardEffect::Sacrifice => apply_sacrifice(state, player_idx),
        CardEffect::ManaClaim { with_curse } => apply_mana_claim(state, player_idx, *with_curse, source_card_id),

        // === Advanced Action effects ===
        CardEffect::SelectUnitForModifier { modifier, duration } => {
            apply_select_unit_for_modifier(state, player_idx, modifier, duration)
        }
        CardEffect::SongOfWindPowered { move_boost } => apply_song_of_wind_powered(
            state,
            player_idx,
            *move_boost,
            source_card_id,
            movement_bonus_applied,
        ),
        CardEffect::RushOfAdrenaline { mode } => {
            apply_rush_of_adrenaline(state, player_idx, *mode, undo)
        }
        CardEffect::DodgeAndWeave { mode } => {
            super::dodge_and_weave::apply_dodge_and_weave(state, player_idx, *mode)
        }
        CardEffect::PowerOfCrystalsBasic => apply_power_of_crystals_basic(state, player_idx),
        CardEffect::PowerOfCrystalsPowered { move_boost } => {
            apply_power_of_crystals_powered(state, player_idx, *move_boost)
        }
        CardEffect::CrystalMasteryBasic => apply_crystal_mastery_basic(state, player_idx),
        CardEffect::CrystalMasteryPowered => apply_crystal_mastery_powered(state, player_idx),
        CardEffect::ManaStormBasic => apply_mana_storm_basic(state, player_idx, undo),
        CardEffect::ManaStormPowered => apply_mana_storm_powered(state, player_idx, undo),
        CardEffect::Training { mode } => apply_training(state, player_idx, *mode, source_card_id),
        CardEffect::SpellForgeBasic => apply_spell_forge_basic(state, player_idx),
        CardEffect::SpellForgePowered => apply_spell_forge_powered(state, player_idx),
        CardEffect::MagicTalentBasic => apply_magic_talent_basic(state, player_idx, undo),
        CardEffect::MagicTalentPowered => apply_magic_talent_powered(state, player_idx, undo),
        CardEffect::BloodOfAncientsBasic => apply_blood_of_ancients_basic(state, player_idx, undo),
        CardEffect::BloodOfAncientsPowered => apply_blood_of_ancients_powered(state, player_idx),
        CardEffect::MaximalEffect { mode } => apply_maximal_effect(state, player_idx, *mode, source_card_id),
        CardEffect::PeacefulMomentAction { influence, allow_refresh } => {
            apply_peaceful_moment_action(state, player_idx, *influence, *allow_refresh)
        }
        CardEffect::PeacefulMomentConvert { influence_remaining, allow_refresh, refreshed } => {
            apply_peaceful_moment_convert(state, player_idx, *influence_remaining, *allow_refresh, *refreshed)
        }

        // === Spell effects (new) ===
        CardEffect::ManaMeltdown { powered } => {
            apply_mana_meltdown(state, player_idx, *powered, undo)
        }
        CardEffect::MindRead { powered } => apply_mind_read(state, player_idx, *powered),
        CardEffect::CallToArms => apply_call_to_arms(state, player_idx),
        CardEffect::FreeRecruit => apply_free_recruit(state, player_idx),
        CardEffect::WingsOfNight => apply_wings_of_night(state, player_idx),
        CardEffect::BannerOfFearPowered => apply_banner_of_fear_powered(state, player_idx),
        CardEffect::PossessEnemy => apply_possess_enemy(state, player_idx),
        CardEffect::Meditation { powered } => apply_meditation(state, player_idx, *powered, undo),
        CardEffect::ReadyUnitsBudget { total_levels } => {
            apply_ready_units_budget(state, player_idx, *total_levels)
        }
        CardEffect::ReadyUnitsForInfluence {
            max_level,
            cost_per_level,
        } => apply_ready_units_for_influence(state, player_idx, *max_level, *cost_per_level),
        CardEffect::GrantWoundImmunity => {
            state.players[player_idx].flags.insert(PlayerFlags::WOUND_IMMUNITY_ACTIVE);
            ResolveResult::Applied
        }

        // === Artifact effects ===
        CardEffect::ReadyAllUnits => apply_ready_all_units(state, player_idx),
        CardEffect::HealAllUnits => apply_heal_all_units(state, player_idx),
        CardEffect::ActivateBannerProtection => {
            state.players[player_idx].flags.insert(PlayerFlags::BANNER_OF_PROTECTION_ACTIVE);
            ResolveResult::Applied
        }
        CardEffect::FamePerEnemyDefeated { amount, exclude_summoned } => {
            apply_fame_per_enemy_defeated(state, player_idx, *amount, *exclude_summoned)
        }
        CardEffect::RollDieForWound { die_count } => {
            apply_roll_die_for_wound(state, player_idx, *die_count, undo)
        }
        CardEffect::RollForCrystals { die_count } => {
            apply_roll_for_crystals(state, player_idx, *die_count, undo)
        }
        CardEffect::BookOfWisdom { mode } => apply_book_of_wisdom(state, player_idx, *mode, source_card_id),
        CardEffect::TomeOfAllSpells { mode } => apply_tome_of_all_spells(state, player_idx, *mode, source_card_id),
        CardEffect::CircletOfProficiencyBasic => apply_circlet_of_proficiency(state, player_idx, EffectMode::Basic),
        CardEffect::ResolveCircletBasicSkill { skill_id } => {
            match crate::skills::activation::resolve_borrowed_skill_step(
                state,
                player_idx,
                skill_id,
                undo,
            ) {
                crate::skills::activation::BorrowedSkillStep::Applied => ResolveResult::Applied,
                crate::skills::activation::BorrowedSkillStep::Skipped => ResolveResult::Skipped,
                crate::skills::activation::BorrowedSkillStep::PendingSet => {
                    ResolveResult::PendingSet
                }
                crate::skills::activation::BorrowedSkillStep::Decomposed(sub_effect) => {
                    ResolveResult::Decomposed(vec![sub_effect])
                }
            }
        }
        CardEffect::CircletOfProficiencyPowered => apply_circlet_of_proficiency(state, player_idx, EffectMode::Powered),
        CardEffect::MysteriousBox => apply_mysterious_box(state, player_idx, undo),
        CardEffect::DruidicStaffBasic => apply_druidic_staff_basic(state, player_idx),
        CardEffect::DruidicStaffMove => {
            apply_druidic_staff_move(state, player_idx, undo.as_deref_mut())
        }
        CardEffect::DruidicStaffPowered => apply_druidic_staff_powered(state, player_idx),
        CardEffect::GainAttackBowResolved {
            amount,
            combat_type,
            element,
        } => apply_gain_attack_bow_resolved(
            state,
            player_idx,
            *amount,
            *combat_type,
            *element,
            source_card_id,
        ),

        // === Terrain-based block (Braevalar One With The Land) ===
        CardEffect::TerrainBasedBlock { bonus } => {
            apply_terrain_based_block(state, player_idx, *bonus, source_card_id)
        }

        // === Terrain cost reduction (Druidic Paths) ===
        CardEffect::SelectHexForCostReduction {
            reduction,
            minimum_cost,
        } => apply_select_hex_for_cost_reduction(
            state,
            player_idx,
            *reduction,
            *minimum_cost,
            source_card_id,
        ),
        CardEffect::SelectTerrainForCostReduction {
            reduction,
            minimum_cost,
        } => apply_select_terrain_for_cost_reduction(
            state,
            player_idx,
            *reduction,
            *minimum_cost,
            source_card_id,
        ),

        // === Unimplemented complex effects ===
        CardEffect::Other { .. } => ResolveResult::Skipped,
    }
}

fn resolve_choice(
    state: &GameState,
    player_idx: usize,
    options: &[CardEffect],
    source_card_id: Option<&CardId>,
) -> ResolveResult {
    let resolvable: Vec<CardEffect> = options
        .iter()
        .filter(|opt| {
            is_resolvable_with_context(
                state,
                player_idx,
                opt,
                None,
                source_card_id.map(CardId::as_str),
            )
        })
        .filter(|opt| is_useful_in_current_combat_phase(state, player_idx, opt))
        .cloned()
        .collect();

    match resolvable.len() {
        0 => ResolveResult::Skipped,
        1 => ResolveResult::Decomposed(resolvable),
        _ => ResolveResult::NeedsChoice(resolvable),
    }
}

/// Returns true if the effect is useful in the current combat context, or if not in combat.
/// Filters out Move and Influence from choices during combat (they have no effect),
/// with exceptions for rule overrides (MoveCardsInCombat, InfluenceCardsInCombat)
/// and Cumbersome enemies in Block phase (move can be spent as block).
fn is_useful_in_current_combat_phase(
    state: &GameState,
    player_idx: usize,
    effect: &CardEffect,
) -> bool {
    let Some(phase) = crate::pvp::combat_phase_for_state(state) else {
        return true;
    };

    match effect {
        CardEffect::GainMove { .. } => {
            // Move is usable in Block phase with cumbersome enemies (PvE only)
            if phase == CombatPhase::Block
                && state.combat.as_ref().is_some_and(|combat| {
                    crate::combat_resolution::has_cumbersome_enemy_in_combat(
                        combat,
                        &state.active_modifiers,
                        &state.players[player_idx].id,
                    )
                })
            {
                return true;
            }
            crate::modifiers::is_rule_active(state, player_idx, RuleOverride::MoveCardsInCombat)
        }
        CardEffect::GainInfluence { .. } => {
            crate::modifiers::is_rule_active(
                state,
                player_idx,
                RuleOverride::InfluenceCardsInCombat,
            )
        }
        _ => true,
    }
}

/// Evaluate a conditional and decompose into the appropriate branch.
fn resolve_conditional(
    state: &GameState,
    player_idx: usize,
    condition: &EffectCondition,
    then_effect: &CardEffect,
    else_effect: &Option<Box<CardEffect>>,
) -> ResolveResult {
    if evaluate_condition(state, player_idx, condition) {
        ResolveResult::Decomposed(vec![then_effect.clone()])
    } else if let Some(else_eff) = else_effect {
        ResolveResult::Decomposed(vec![*else_eff.clone()])
    } else {
        ResolveResult::Skipped
    }
}

/// Evaluate a scaling factor and produce a scaled version of the base effect.
fn resolve_scaling(
    state: &GameState,
    player_idx: usize,
    factor: &ScalingFactor,
    base_effect: &CardEffect,
    bonus_per_count: Option<u32>,
    maximum: Option<u32>,
) -> ResolveResult {
    let count = evaluate_scaling(state, player_idx, factor);
    let per_count = bonus_per_count.unwrap_or(1);
    let bonus = count * per_count;
    let bonus = bonus.min(maximum.unwrap_or(u32::MAX));
    let scaled = scale_effect(base_effect, bonus);
    ResolveResult::Decomposed(vec![scaled])
}
