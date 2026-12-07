//! Skill-specific choice side effects.

use crate::undo::UndoStack;
use mk_types::enums::ManaColor;
use mk_types::pending::{ChoiceResolution, PendingChoice};
use mk_types::state::GameState;

const GOLDYX_UNIVERSAL_POWER: &str = "goldyx_universal_power";
const WOLFHAWK_DUELING: &str = "wolfhawk_dueling";
const KRANG_CURSE: &str = "krang_curse";
const BRAEVALAR_FORKED_LIGHTNING: &str = "braevalar_forked_lightning";
const WOLFHAWK_KNOW_YOUR_PREY: &str = "wolfhawk_know_your_prey";
const KRANG_PUPPET_MASTER: &str = "krang_puppet_master";
const BRAEVALAR_SHAPESHIFT: &str = "braevalar_shapeshift";
const KRANG_BATTLE_FRENZY: &str = "krang_battle_frenzy";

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
            // Consume the basic mana token of the chosen color and push modifiers.
            if choice_index < available_colors.len() {
                let color = available_colors[choice_index];
                let mana_color = ManaColor::from(color);
                let player = &mut state.players[player_idx];
                if let Some(idx) = player.pure_mana.iter().position(|t| t.color == mana_color) {
                    player.pure_mana.remove(idx);
                }
                // Push Universal Power modifiers via the action_pipeline helper
                let skill_id = choice
                    .skill_id
                    .clone()
                    .unwrap_or_else(|| mk_types::ids::SkillId::from(GOLDYX_UNIVERSAL_POWER));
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
                    .unwrap_or_else(|| mk_types::ids::SkillId::from(WOLFHAWK_DUELING));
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
                    .unwrap_or_else(|| mk_types::ids::SkillId::from(KRANG_CURSE));
                super::skills_complex::setup_curse_mode(state, player_idx, &skill_id, &enemy_id);
            }
        }
        ChoiceResolution::CurseMode {
            ref enemy_instance_id,
            has_arcane_immunity: _,
            has_multi_attack,
        } => {
            let skill_id = choice
                .skill_id
                .clone()
                .unwrap_or_else(|| mk_types::ids::SkillId::from(KRANG_CURSE));
            let eid = enemy_instance_id.clone();
            super::skills_complex::execute_curse_mode(
                state,
                player_idx,
                &skill_id,
                &eid,
                *has_multi_attack,
                choice_index,
            );
        }
        ChoiceResolution::CurseAttackIndex {
            ref enemy_instance_id,
            ..
        } => {
            let skill_id = choice
                .skill_id
                .clone()
                .unwrap_or_else(|| mk_types::ids::SkillId::from(KRANG_CURSE));
            let eid = enemy_instance_id.clone();
            super::skills_complex::execute_curse_attack_index(
                state,
                player_idx,
                &skill_id,
                &eid,
                choice_index,
            );
        }
        ChoiceResolution::ForkedLightningTarget {
            remaining,
            ref already_targeted,
        } => {
            let skill_id = choice
                .skill_id
                .clone()
                .unwrap_or_else(|| mk_types::ids::SkillId::from(BRAEVALAR_FORKED_LIGHTNING));
            let targeted = already_targeted.clone();
            super::skills_complex::execute_forked_lightning_target(
                state,
                player_idx,
                &skill_id,
                *remaining,
                &targeted,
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
                    .unwrap_or_else(|| mk_types::ids::SkillId::from(WOLFHAWK_KNOW_YOUR_PREY));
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
                    .unwrap_or_else(|| mk_types::ids::SkillId::from(WOLFHAWK_KNOW_YOUR_PREY));
                let eid = enemy_instance_id.clone();
                let opt = options[choice_index].clone();
                super::skills_complex::execute_know_your_prey_option(
                    state, player_idx, &skill_id, &eid, &opt,
                );
            }
        }
        ChoiceResolution::PuppetMasterSelectToken { ref token_indices } => {
            if choice_index < token_indices.len() {
                let token_idx = token_indices[choice_index];
                let skill_id = choice
                    .skill_id
                    .clone()
                    .unwrap_or_else(|| mk_types::ids::SkillId::from(KRANG_PUPPET_MASTER));
                super::skills_complex::execute_puppet_master_select_token(
                    state, player_idx, &skill_id, token_idx,
                );
            }
        }
        ChoiceResolution::PuppetMasterUseMode {
            token_index,
            attack_value,
            attack_element,
            block_value,
            block_element,
        } => {
            super::skills_complex::execute_puppet_master_use_mode(
                state,
                player_idx,
                *token_index,
                choice_index,
                *attack_value,
                *attack_element,
                *block_value,
                *block_element,
            );
        }
        ChoiceResolution::ShapeshiftCardSelect { ref options } => {
            let skill_id = choice
                .skill_id
                .clone()
                .unwrap_or_else(|| mk_types::ids::SkillId::from(BRAEVALAR_SHAPESHIFT));
            let opts = options.clone();
            super::skills_complex::execute_shapeshift_card_select(
                state,
                player_idx,
                &skill_id,
                &opts,
                choice_index,
            );
        }
        ChoiceResolution::ShapeshiftTypeSelect {
            ref card_id,
            hand_index,
            ref original_type,
            amount,
            ref element,
        } => {
            let skill_id = choice
                .skill_id
                .clone()
                .unwrap_or_else(|| mk_types::ids::SkillId::from(BRAEVALAR_SHAPESHIFT));
            let cid = card_id.clone();
            let ot = *original_type;
            let el = *element;
            super::skills_complex::execute_shapeshift_type_select(
                state,
                player_idx,
                &skill_id,
                &cid,
                *hand_index,
                ot,
                *amount,
                el,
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
            let eids = eligible_enemy_ids.clone();
            let is_ret = *is_return;
            super::skills_interactive::execute_natures_vengeance_target(
                state,
                player_idx,
                &eids,
                choice_index,
                is_ret,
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
            let ids = die_ids.clone();
            super::skills_interactive::execute_source_opening_die_select(
                state,
                player_idx,
                &ids,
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
        ChoiceResolution::MasterOfChaosGoldChoice => {}
        _ => unreachable!("non-skill choice passed to skill resolution"),
    }
    Ok(())
}

pub(crate) fn after_resolution(
    state: &mut GameState,
    player_idx: usize,
    skill_id: Option<&mk_types::ids::SkillId>,
    choice_index: usize,
) {
    if let Some(sid) = skill_id {
        if sid.as_str() == KRANG_BATTLE_FRENZY && choice_index == 1 {
            let flipped = &mut state.players[player_idx].skill_flip_state.flipped_skills;
            if !flipped.contains(sid) {
                flipped.push(sid.clone());
            }
        }
    }
}
