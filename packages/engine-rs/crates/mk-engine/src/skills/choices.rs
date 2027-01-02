//! Owns skill-specific choice resolution delegated by the effect queue.
//! The queue handles continuations without importing the action pipeline.

use crate::undo::UndoStack;
use mk_data::skills::{
    SKILL_BRAEVALAR_FORKED_LIGHTNING, SKILL_BRAEVALAR_NATURES_VENGEANCE, SKILL_BRAEVALAR_SHAPESHIFT,
    SKILL_GOLDYX_UNIVERSAL_POWER, SKILL_KRANG_ARCANE_DISGUISE, SKILL_KRANG_BATTLE_FRENZY,
    SKILL_KRANG_CURSE, SKILL_KRANG_PUPPET_MASTER, SKILL_WOLFHAWK_DUELING,
    SKILL_WOLFHAWK_KNOW_YOUR_PREY, SKILL_WOLFHAWK_WOLFS_HOWL,
};
use mk_types::ids::SkillId;
use mk_types::pending::{ChoiceResolution, EnemyAttackIndexTarget, PendingChoice};
use mk_types::state::GameState;

fn choice_skill_id(choice: &PendingChoice, fallback: &str) -> SkillId {
    choice
        .skill_id
        .clone()
        .unwrap_or_else(|| SkillId::from(fallback))
}

pub(crate) fn resolve(
    state: &mut GameState,
    player_idx: usize,
    choice_index: usize,
    choice: &PendingChoice,
    resolution: &ChoiceResolution,
    mut undo: Option<&mut UndoStack>,
) -> Result<(), String> {
    match resolution {
        ChoiceResolution::UniversalPowerMana { available_colors } => {
            if let Some(&color) = available_colors.get(choice_index) {
                let Some(consumed_color) = crate::mana::consume_mana_cost(state, player_idx, color)
                else {
                    return Err("Universal Power mana is no longer available".into());
                };
                crate::card_play::check_mana_enhancement_trigger(
                    state,
                    player_idx,
                    consumed_color,
                );
                // Push Universal Power modifiers via the skill activation helper
                let skill_id = choice
                    .skill_id
                    .clone()
                    .unwrap_or_else(|| mk_types::ids::SkillId::from(SKILL_GOLDYX_UNIVERSAL_POWER));
                super::activation::push_universal_power_modifiers(
                    state, player_idx, &skill_id, color,
                );
            }
        }
        ChoiceResolution::RegenerateMana {
            sources,
            bonus_color,
        } => {
            // Consume the specific mana source, remove wound, conditionally draw
            if choice_index < sources.len() {
                let source = &sources[choice_index];
                if let Err(err) = super::skills_complex::execute_regenerate(
                    state,
                    player_idx,
                    source,
                    *bonus_color,
                    undo.as_deref_mut(),
                ) {
                    return Err(format!("{err:?}"));
                }
            }
        }
        ChoiceResolution::DuelingTarget { eligible_enemy_ids } => {
            // Target the chosen enemy for dueling
            if choice_index < eligible_enemy_ids.len() {
                let enemy_id = eligible_enemy_ids[choice_index].clone();
                let skill_id = choice
                    .skill_id
                    .clone()
                    .unwrap_or_else(|| mk_types::ids::SkillId::from(SKILL_WOLFHAWK_DUELING));
                super::skills_complex::apply_dueling_target_pub(
                    state, player_idx, &skill_id, &enemy_id,
                );
            }
        }
        ChoiceResolution::InvocationDiscard { ref options } => {
            if choice_index < options.len() {
                let opt = options[choice_index].clone();
                super::skills_complex::execute_invocation(state, player_idx, &opt);
            }
        }
        ChoiceResolution::PolarizationConvert { ref options } => {
            if choice_index < options.len() {
                let opt = options[choice_index].clone();
                if !super::skills_complex::execute_polarization(state, player_idx, &opt) {
                    return Err("Polarization die is unavailable".into());
                }
            }
        }
        ChoiceResolution::CurseTarget {
            ref eligible_enemy_ids,
        } => {
            if choice_index < eligible_enemy_ids.len() {
                let enemy_id = eligible_enemy_ids[choice_index].clone();
                let skill_id = choice
                    .skill_id
                    .clone()
                    .unwrap_or_else(|| mk_types::ids::SkillId::from(SKILL_KRANG_CURSE));
                super::skills_complex::setup_curse_mode(state, player_idx, &skill_id, &enemy_id);
            }
        }
        ChoiceResolution::CurseMode {
            ref enemy_instance_id,
            ..
        } => {
            let skill_id = choice_skill_id(choice, SKILL_KRANG_CURSE);
            let eid = enemy_instance_id.clone();
            super::skills_complex::execute_curse_mode(
                state,
                player_idx,
                &skill_id,
                &eid,
                choice_index,
            );
        }
        ChoiceResolution::EnemyAttackIndex {
            ref enemy_instance_id,
            target,
        } => {
            let eid = enemy_instance_id.clone();
            match target {
                EnemyAttackIndexTarget::Curse => {
                    let skill_id = choice_skill_id(choice, SKILL_KRANG_CURSE);
                    super::skills_complex::execute_curse_attack_index(
                        state,
                        player_idx,
                        &skill_id,
                        &eid,
                        choice_index,
                    );
                }
                EnemyAttackIndexTarget::NaturesVengeance { is_return } => {
                    let skill_id = choice_skill_id(choice, SKILL_BRAEVALAR_NATURES_VENGEANCE);
                    super::skills_interactive::execute_natures_vengeance_attack_index(
                        state,
                        player_idx,
                        &skill_id,
                        &eid,
                        choice_index,
                        *is_return,
                    );
                }
                EnemyAttackIndexTarget::WolfsHowl => {
                    let skill_id = choice_skill_id(choice, SKILL_WOLFHAWK_WOLFS_HOWL);
                    super::skills_interactive::execute_wolfs_howl_attack_index(
                        state,
                        player_idx,
                        &skill_id,
                        &eid,
                        choice_index,
                    );
                }
                EnemyAttackIndexTarget::SelectEnemyAttackReduction {
                    amount,
                    minimum,
                    unit_index,
                } => {
                    let num_attacks = state
                        .combat
                        .as_deref()
                        .and_then(|c| c.enemies.iter().find(|e| e.instance_id.as_str() == eid))
                        .and_then(crate::combat_resolution::enemy_definition)
                        .map(mk_data::enemies::attack_count)
                        .unwrap_or(1);
                    if choice_index >= num_attacks {
                        return Err(format!(
                            "EnemyAttackIndex: invalid choice_index {choice_index} (attacks {num_attacks})"
                        ));
                    }
                    let source = crate::select_enemy::select_enemy_modifier_source(
                        state.players[player_idx].id.clone(),
                        choice.card_id.as_ref(),
                        *unit_index,
                    );
                    crate::select_enemy::push_single_attack_reduction_modifier(
                        state,
                        player_idx,
                        &eid,
                        source,
                        *amount,
                        *minimum,
                        choice_index,
                    );
                }
            }
        }
        ChoiceResolution::ForkedLightningTarget {
            remaining,
            ref already_targeted,
        } => {
            let skill_id = choice
                .skill_id
                .clone()
                .unwrap_or_else(|| mk_types::ids::SkillId::from(SKILL_BRAEVALAR_FORKED_LIGHTNING));
            super::skills_complex::execute_forked_lightning_target(
                state,
                player_idx,
                &skill_id,
                *remaining,
                already_targeted,
                choice_index,
            );
        }
        ChoiceResolution::KnowYourPreyTarget {
            ref eligible_enemy_ids,
        } => {
            if choice_index < eligible_enemy_ids.len() {
                let enemy_id = eligible_enemy_ids[choice_index].clone();
                let skill_id = choice
                    .skill_id
                    .clone()
                    .unwrap_or_else(|| mk_types::ids::SkillId::from(SKILL_WOLFHAWK_KNOW_YOUR_PREY));
                super::skills_complex::setup_know_your_prey_options(
                    state, player_idx, &skill_id, &enemy_id,
                );
            }
        }
        ChoiceResolution::KnowYourPreyOption {
            ref enemy_instance_id,
            ref options,
        } => {
            if choice_index < options.len() {
                let skill_id = choice
                    .skill_id
                    .clone()
                    .unwrap_or_else(|| mk_types::ids::SkillId::from(SKILL_WOLFHAWK_KNOW_YOUR_PREY));
                let eid = enemy_instance_id.clone();
                let opt = options[choice_index].clone();
                super::skills_complex::execute_know_your_prey_option(
                    state, player_idx, &skill_id, &eid, &opt,
                );
            }
        }
        ChoiceResolution::PuppetMasterMode => {
            let skill_id = choice_skill_id(choice, SKILL_KRANG_PUPPET_MASTER);
            super::skills_complex::execute_puppet_master_mode(
                state,
                player_idx,
                &skill_id,
                choice_index,
            )?;
        }
        ChoiceResolution::PuppetMasterKeepSelect { ref token_indices } => {
            let Some(&token_idx) = token_indices.get(choice_index) else {
                return Err("Puppet Master: invalid keep choice index".into());
            };
            super::skills_complex::execute_puppet_master_keep_select(state, player_idx, token_idx)?;
        }
        ChoiceResolution::PuppetMasterSelectToken { ref token_indices } => {
            let Some(&token_idx) = token_indices.get(choice_index) else {
                return Err("Puppet Master: invalid token choice index".into());
            };
            let skill_id = choice_skill_id(choice, SKILL_KRANG_PUPPET_MASTER);
            super::skills_complex::execute_puppet_master_select_token(
                state, player_idx, &skill_id, token_idx,
            );
        }
        ChoiceResolution::PuppetMasterUseMode {
            token_index,
            allow_attack,
            allow_block,
            attack_elements,
            block_value,
            block_element,
        } => {
            super::skills_complex::execute_puppet_master_use_mode(
                state,
                player_idx,
                *token_index,
                *allow_attack,
                *allow_block,
                choice_index,
                *attack_elements,
                *block_value,
                *block_element,
            )?;
        }
        ChoiceResolution::ShapeshiftCardSelect { ref options } => {
            let skill_id = choice
                .skill_id
                .clone()
                .unwrap_or_else(|| mk_types::ids::SkillId::from(SKILL_BRAEVALAR_SHAPESHIFT));
            super::skills_complex::execute_shapeshift_card_select(
                state,
                player_idx,
                &skill_id,
                options,
                choice_index,
            );
        }
        ChoiceResolution::ShapeshiftTypeSelect {
            ref card_id,
            ..
        } => {
            let skill_id = choice
                .skill_id
                .clone()
                .unwrap_or_else(|| mk_types::ids::SkillId::from(SKILL_BRAEVALAR_SHAPESHIFT));
            let cid = card_id.clone();
            super::skills_complex::execute_shapeshift_type_select(
                state,
                player_idx,
                &skill_id,
                &cid,
                choice_index,
            );
        }
        ChoiceResolution::RitualOfPainDiscard { max_wounds } => {
            let mw = *max_wounds;
            super::skills_interactive::execute_ritual_of_pain_discard(
                state,
                player_idx,
                choice_index,
                mw,
            );
        }
        ChoiceResolution::NaturesVengeanceTarget {
            ref eligible_enemy_ids,
            is_return,
        } => {
            let skill_id = choice_skill_id(choice, SKILL_BRAEVALAR_NATURES_VENGEANCE);
            let eids = eligible_enemy_ids.clone();
            let is_ret = *is_return;
            super::skills_interactive::execute_natures_vengeance_target(
                state,
                player_idx,
                &skill_id,
                &eids,
                choice_index,
                is_ret,
            );
        }
        ChoiceResolution::WolfsHowlArmorTarget {
            ref eligible_enemy_ids,
        } => {
            let skill_id = choice_skill_id(choice, SKILL_WOLFHAWK_WOLFS_HOWL);
            let eids = eligible_enemy_ids.clone();
            super::skills_interactive::execute_wolfs_howl_armor_target(
                state,
                player_idx,
                &skill_id,
                &eids,
                choice_index,
            );
        }
        ChoiceResolution::WolfsHowlAttackTarget {
            ref eligible_enemy_ids,
        } => {
            let skill_id = choice_skill_id(choice, SKILL_WOLFHAWK_WOLFS_HOWL);
            let eids = eligible_enemy_ids.clone();
            super::skills_interactive::execute_wolfs_howl_attack_target(
                state,
                player_idx,
                &skill_id,
                &eids,
                choice_index,
            );
        }

        ChoiceResolution::ManaOverloadColorSelect => {
            super::skills_interactive::execute_mana_overload_color_select(
                state,
                player_idx,
                choice_index,
            );
        }
        ChoiceResolution::SourceOpeningDieSelect { ref die_ids } => {
            super::skills_interactive::execute_source_opening_die_select(
                state,
                player_idx,
                die_ids,
                choice_index,
                undo,
            );
        }
        ChoiceResolution::SecretWaysLake => {
            if choice_index == 1 {
                let consumed = crate::effect_queue::consume_blue_lake_mana(state, player_idx)
                    .ok_or_else(|| "Lake payment is no longer available".to_string())?;
                crate::card_play::check_mana_enhancement_trigger(state, player_idx, consumed);
            }
        }
        ChoiceResolution::FlightDestination { ref options } => {
            let option = options
                .get(choice_index)
                .cloned()
                .ok_or_else(|| "Flight: invalid destination index".to_string())?;
            super::skills_complex::execute_flight_destination(state, player_idx, &option, undo)?;
        }
        ChoiceResolution::MasterOfChaosGoldChoice => {}
        _ => unreachable!("non-skill choice passed to skill resolution"),
    }
    Ok(())
}

pub(crate) fn after_resolution(
    state: &mut GameState,
    player_idx: usize,
    skill_id: Option<&mk_types::ids::SkillId>,
    is_borrowed: bool,
    choice_index: usize,
) {
    if is_borrowed {
        return;
    }
    if let Some(sid) = skill_id {
        if choice_index == 1
            && matches!(
                sid.as_str(),
                SKILL_KRANG_BATTLE_FRENZY | SKILL_KRANG_ARCANE_DISGUISE
            )
        {
            let flipped = &mut state.players[player_idx].skill_flip_state.flipped_skills;
            if !flipped.contains(sid) {
                flipped.push(sid.clone());
            }
        }
    }
}
