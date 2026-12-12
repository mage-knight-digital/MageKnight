//! Interactive skills: prayer of weather, ritual of pain, nature's vengeance,
//! return interactive skill, master of chaos, mana overload, source opening.
//!
//! Unreturned center occupancy lives explicitly in `GameState::interactive_skill_center`
//! keyed by `(skill_id, owner_id)` with per-placement `placement_turn` and typed
//! `InteractiveSkillPayload`, while post-return Source Opening end-of-turn settlement
//! lives in `GameState::pending_source_opening_returns`. Genuine mechanical modifiers
//! (such as Nature's Vengeance's `NaturesVengeanceAttackBonus`) are kept separate from
//! occupancy.

use mk_data::cards::CARD_WOUND;
use mk_data::skills::{
    SKILL_ARYTHEA_RITUAL_OF_PAIN, SKILL_BRAEVALAR_NATURES_VENGEANCE, SKILL_GOLDYX_SOURCE_OPENING,
    SKILL_KRANG_MASTER_OF_CHAOS, SKILL_TOVAK_MANA_OVERLOAD,
};
use mk_types::enums::*;
use mk_types::ids::{PlayerId, SkillId, SourceDieId};
use mk_types::modifier::{ActiveModifier, ModifierDuration, ModifierEffect, ModifierScope, ModifierSource};
use mk_types::pending::ActivePending;
use mk_types::state::*;

use crate::{combat_resolution, effect_queue};
use crate::undo::UndoStack;

use crate::action_result::{ApplyError, ApplyResult};
use super::activation as skills;


// =============================================================================
// Interactive skill center lifecycle helpers
// =============================================================================

/// Remove only `OtherPlayers` mechanical modifiers created by `(skill_id, owner_id)`.
/// Never touches `SelfScope` or `OneEnemy` modifiers owned by that player.
fn remove_center_modifiers_for_placement(
    active_modifiers: &mut Vec<ActiveModifier>,
    skill_id: &SkillId,
    owner_id: &PlayerId,
) {
    active_modifiers.retain(|m| {
        !(matches!(
            &m.source,
            ModifierSource::Skill {
                skill_id: sid,
                player_id: oid,
            } if sid == skill_id && oid == owner_id
        ) && matches!(m.scope, ModifierScope::OtherPlayers))
    });
}

/// Place an interactive skill in the center: flip face-down, upsert explicit placement
/// with per-placement `placement_turn`, and attach any genuine `OtherPlayers` mechanical modifier.
pub(crate) fn place_skill_in_center(
    state: &mut GameState,
    player_idx: usize,
    skill_id: &SkillId,
    payload: InteractiveSkillPayload,
) {
    let owner_id = state.players[player_idx].id.clone();

    let flipped = &mut state.players[player_idx].skill_flip_state.flipped_skills;
    if !flipped.contains(skill_id) {
        flipped.push(skill_id.clone());
    }

    // Guarantee at most one placement (and mechanical center modifier) per (skill_id, owner_id).
    state
        .interactive_skill_center
        .retain(|p| !(p.skill_id == *skill_id && p.owner_id == owner_id));
    remove_center_modifiers_for_placement(&mut state.active_modifiers, skill_id, &owner_id);

    state.interactive_skill_center.push(InteractiveSkillPlacement {
        skill_id: skill_id.clone(),
        owner_id,
        placement_turn: state.turn_number,
        payload,
    });

    if matches!(payload, InteractiveSkillPayload::NaturesVengeance) {
        skills::push_skill_modifier(
            state,
            player_idx,
            skill_id,
            ModifierDuration::Round,
            ModifierScope::OtherPlayers,
            ModifierEffect::NaturesVengeanceAttackBonus { amount: 1 },
        );
    }
}

/// Uniform cooperative/solo eligibility shared by `ReturnInteractiveSkill` and `ManaOverload`.
/// - Multiplayer (`dummy_player.is_none()`): any player other than the owner.
/// - Solo (`dummy_player.is_some()`): the owner on the next turn only (`turn == placement_turn + 1`).
pub(crate) fn is_center_placement_usable_by(
    state: &GameState,
    placement: &InteractiveSkillPlacement,
    player_id: &PlayerId,
) -> bool {
    if state.dummy_player.is_some() {
        placement.owner_id == *player_id
            && state.turn_number == placement.placement_turn.saturating_add(1)
    } else {
        placement.owner_id != *player_id
    }
}

/// End-of-round gate for `ReturnInteractiveSkill`: once end-of-round is announced, a player
/// whose final turn has already ended can no longer return center skills.
fn can_player_return_interactive_skills(state: &GameState, player_id: &PlayerId) -> bool {
    if state.end_of_round_announced_by.is_none() {
        return true;
    }
    let is_active = state
        .players
        .iter()
        .position(|p| p.id == *player_id)
        .is_some_and(|idx| crate::legal_actions::is_active_player(state, idx));
    is_active || state.players_with_final_turn.contains(player_id)
}

/// Full manual-return eligibility predicate for a center placement: combines the end-of-round
/// final-turn gate, manual returnability, combat requirement, and cooperative/solo ownership window.
pub(crate) fn is_center_placement_returnable_by(
    state: &GameState,
    placement: &InteractiveSkillPlacement,
    player_id: &PlayerId,
) -> bool {
    can_player_return_interactive_skills(state, player_id)
        && placement.payload.is_manually_returnable()
        && (!placement.payload.requires_combat_to_return() || state.combat.is_some())
        && is_center_placement_usable_by(state, placement, player_id)
}

/// Auto-trigger and consume an eligible `ManaOverload` center placement matching `consumed_color`.
pub(crate) fn consume_mana_overload_for_player(
    state: &mut GameState,
    player_idx: usize,
    consumed_color: ManaColor,
) -> bool {
    let player_id = &state.players[player_idx].id;
    let Some(idx) = state.interactive_skill_center.iter().position(|p| {
        matches!(
            p.payload,
            InteractiveSkillPayload::ManaOverload { marked_color } if marked_color == consumed_color
        ) && is_center_placement_usable_by(state, p, player_id)
    }) else {
        return false;
    };
    let placement = state.interactive_skill_center.remove(idx);
    remove_center_modifiers_for_placement(
        &mut state.active_modifiers,
        &placement.skill_id,
        &placement.owner_id,
    );
    true
}

/// Remove all center placements matching `should_expire` and strip their `OtherPlayers`
/// mechanical modifiers.
fn expire_interactive_skills_where(
    state: &mut GameState,
    mut should_expire: impl FnMut(&InteractiveSkillPlacement) -> bool,
) {
    let mut expired = Vec::new();
    state.interactive_skill_center.retain(|p| {
        if should_expire(p) {
            expired.push((p.skill_id.clone(), p.owner_id.clone()));
            false
        } else {
            true
        }
    });
    for (skill_id, owner_id) in &expired {
        remove_center_modifiers_for_placement(&mut state.active_modifiers, skill_id, owner_id);
    }
}

/// Expire all center placements owned by `player_id` and their `OtherPlayers` mechanical modifiers.
/// Used on multiplayer turn start, skipped flipped-token turns, and extended consecutive turns
/// (`The Right Moment` and `Time Bending`).
pub(crate) fn expire_interactive_skills_for_player(
    state: &mut GameState,
    player_id: &PlayerId,
) {
    expire_interactive_skills_where(state, |p| p.owner_id == *player_id);
}

/// Solo turn start: expire each placement owned by `player_id` independently once its next-turn
/// return window (`placement_turn + 1`) has passed.
pub(crate) fn expire_solo_interactive_skills(state: &mut GameState, player_id: &PlayerId) {
    let turn_number = state.turn_number;
    expire_interactive_skills_where(state, |p| {
        p.owner_id == *player_id && turn_number > p.placement_turn.saturating_add(1)
    });
}

/// Clear all remaining center placements (and their `OtherPlayers` modifiers) and unsettled
/// Source Opening returns at round end or terminal game end, expiring any Turn-duration modifiers
/// held by unsettled returners so allowances such as `ExtraSourceDie` cannot leak into the next round.
pub(crate) fn clear_interactive_skill_center_for_round(state: &mut GameState) {
    for entry in &state.pending_source_opening_returns {
        crate::action_pipeline::expire_modifiers_turn_end(
            &mut state.active_modifiers,
            &entry.returning_player_id,
        );
    }
    expire_interactive_skills_where(state, |_| true);
    state.pending_source_opening_returns.clear();
}


// =============================================================================
// Interactive skill handlers
// =============================================================================


/// Prayer of Weather: terrain cost -2 for owner, place in center.
pub(crate) fn apply_prayer_of_weather(
    state: &mut GameState,
    player_idx: usize,
    skill_id: &SkillId,
) -> Result<ApplyResult, ApplyError> {
    use mk_types::modifier::{ModifierDuration, ModifierEffect, ModifierScope, TerrainOrAll};

    // Owner benefit: all terrain costs -2 (min 1) this turn
    skills::push_skill_modifier(state, player_idx, skill_id,
        ModifierDuration::Turn, ModifierScope::SelfScope,
        ModifierEffect::TerrainCost {
            terrain: TerrainOrAll::All,
            amount: -2,
            minimum: 1,
            replace_cost: None,
            coordinate: None,
        });

    place_skill_in_center(
        state,
        player_idx,
        skill_id,
        InteractiveSkillPayload::PrayerOfWeather,
    );

    Ok(ApplyResult { needs_reenumeration: true, game_ended: false, events: Vec::new() })
}


/// Ritual of Pain: optionally discard 0-2 wounds, place in center.
pub(crate) fn apply_ritual_of_pain(
    state: &mut GameState,
    player_idx: usize,
    skill_id: &SkillId,
) -> Result<ApplyResult, ApplyError> {
    use mk_types::pending::ChoiceResolution;

    let wound_count = state.players[player_idx].hand.iter()
        .filter(|c| c.as_str() == CARD_WOUND)
        .count();

    if wound_count == 0 {
        // No wounds — skip straight to center placement
        place_skill_in_center(
            state,
            player_idx,
            skill_id,
            InteractiveSkillPayload::RitualOfPain,
        );
    } else {
        // Options 0..=max_wounds — choice_index IS the discard count
        let max_wounds = wound_count.min(2);
        super::set_skill_placeholder_choice(
            state,
            player_idx,
            skill_id,
            max_wounds + 1,
            ChoiceResolution::RitualOfPainDiscard { max_wounds },
        );
    }

    Ok(ApplyResult { needs_reenumeration: true, game_ended: false, events: Vec::new() })
}


/// Execute Ritual of Pain discard resolution.
pub(crate) fn execute_ritual_of_pain_discard(
    state: &mut GameState,
    player_idx: usize,
    choice_index: usize,
    _max_wounds: usize,
) {
    let skill_id = SkillId::from(SKILL_ARYTHEA_RITUAL_OF_PAIN);

    // Discard `choice_index` wounds from hand
    let mut wounds_to_remove = choice_index;
    let player = &mut state.players[player_idx];
    player.hand.retain(|c| {
        if wounds_to_remove > 0 && c.as_str() == CARD_WOUND {
            wounds_to_remove -= 1;
            false
        } else {
            true
        }
    });

    if let Some(ref mut count) = state.wound_pile_count {
        *count += (choice_index - wounds_to_remove) as u32;
    }

    place_skill_in_center(
        state,
        player_idx,
        &skill_id,
        InteractiveSkillPayload::RitualOfPain,
    );
}


/// Nature's Vengeance: target an enemy for attack -1 + cumbersome.
pub(crate) fn apply_natures_vengeance(
    state: &mut GameState,
    player_idx: usize,
    skill_id: &SkillId,
) -> Result<ApplyResult, ApplyError> {
    use mk_types::pending::ChoiceResolution;

    let combat = state.combat.as_ref()
        .ok_or_else(|| ApplyError::InternalError("Nature's Vengeance: no combat".into()))?;

    let eligible: Vec<String> = combat.enemies.iter()
        .filter(|e| {
            !e.is_defeated && !e.is_summoner_hidden
            && mk_data::enemies::get_enemy(e.enemy_id.as_str()).is_some_and( |def| {
                !combat_resolution::has_ability(def, EnemyAbilityType::Summon)
                && !combat_resolution::has_ability(def, EnemyAbilityType::SummonGreen)
            })
        })
        .map(|e| e.instance_id.as_str().to_string())
        .collect();

    match eligible.len() {
        0 => {
            // Fizzle — don't place in center
        }
        1 => {
            apply_natures_vengeance_effects(state, player_idx, &eligible[0]);
            place_skill_in_center(
                state,
                player_idx,
                skill_id,
                InteractiveSkillPayload::NaturesVengeance,
            );
        }
        count => {
            super::set_skill_placeholder_choice(
                state,
                player_idx,
                skill_id,
                count,
                ChoiceResolution::NaturesVengeanceTarget {
                    eligible_enemy_ids: eligible,
                    is_return: false,
                },
            );
        }
    }

    Ok(ApplyResult { needs_reenumeration: true, game_ended: false, events: Vec::new() })
}


/// Apply Nature's Vengeance effects to a target enemy: Attack -1 + Cumbersome.
pub(crate) fn apply_natures_vengeance_effects(state: &mut GameState, player_idx: usize, enemy_instance_id: &str) {
    let skill_id = SkillId::from(SKILL_BRAEVALAR_NATURES_VENGEANCE);

    // Attack -1 modifier
    skills::push_skill_modifier(state, player_idx, &skill_id,
        mk_types::modifier::ModifierDuration::Combat,
        mk_types::modifier::ModifierScope::OneEnemy { enemy_id: enemy_instance_id.to_string() },
        mk_types::modifier::ModifierEffect::EnemyStat {
            stat: mk_types::modifier::EnemyStat::Attack,
            amount: -1,
            minimum: 0,
            attack_index: None,
            per_resistance: false,
            fortified_amount: None,
            exclude_resistance: None,
        });

    // GrantEnemyAbility(Cumbersome) modifier
    skills::push_skill_modifier(state, player_idx, &skill_id,
        mk_types::modifier::ModifierDuration::Combat,
        mk_types::modifier::ModifierScope::OneEnemy { enemy_id: enemy_instance_id.to_string() },
        mk_types::modifier::ModifierEffect::GrantEnemyAbility {
            ability: EnemyAbilityType::Cumbersome,
        });
}


/// Execute Nature's Vengeance target resolution (from choice).
pub(crate) fn execute_natures_vengeance_target(
    state: &mut GameState,
    player_idx: usize,
    eligible_enemy_ids: &[String],
    choice_index: usize,
    is_return: bool,
) {
    if let Some(enemy_id) = eligible_enemy_ids.get(choice_index) {
        apply_natures_vengeance_effects(state, player_idx, enemy_id);
        if !is_return {
            let skill_id = SkillId::from(SKILL_BRAEVALAR_NATURES_VENGEANCE);
            place_skill_in_center(
                state,
                player_idx,
                &skill_id,
                InteractiveSkillPayload::NaturesVengeance,
            );
        }
    }
}


/// Return an interactive skill from the center to its owner, giving the returner a benefit.
pub(crate) fn apply_return_interactive_skill(
    state: &mut GameState,
    player_idx: usize,
    skill_id: &SkillId,
) -> Result<ApplyResult, ApplyError> {
    use mk_types::modifier::*;
    use mk_types::pending::ChoiceResolution;

    let returner_id = state.players[player_idx].id.clone();

    let placement_idx = state
        .interactive_skill_center
        .iter()
        .position(|p| {
            p.skill_id == *skill_id && is_center_placement_returnable_by(state, p, &returner_id)
        })
        .ok_or_else(|| {
            ApplyError::InternalError(format!(
                "ReturnInteractiveSkill: no eligible center placement for {}",
                skill_id.as_str()
            ))
        })?;

    let placement = state.interactive_skill_center.remove(placement_idx);
    remove_center_modifiers_for_placement(
        &mut state.active_modifiers,
        &placement.skill_id,
        &placement.owner_id,
    );

    match placement.payload {
        InteractiveSkillPayload::PrayerOfWeather => {
            skills::push_skill_modifier(
                state,
                player_idx,
                skill_id,
                ModifierDuration::Turn,
                ModifierScope::SelfScope,
                ModifierEffect::TerrainCost {
                    terrain: TerrainOrAll::All,
                    amount: -1,
                    minimum: 1,
                    replace_cost: None,
                    coordinate: None,
                },
            );
        }
        InteractiveSkillPayload::RitualOfPain => {
            skills::push_skill_modifier(
                state,
                player_idx,
                skill_id,
                ModifierDuration::Turn,
                ModifierScope::SelfScope,
                ModifierEffect::RuleOverride {
                    rule: RuleOverride::WoundsPlayableSideways,
                },
            );
            skills::push_skill_modifier(
                state,
                player_idx,
                skill_id,
                ModifierDuration::Turn,
                ModifierScope::SelfScope,
                ModifierEffect::SidewaysValue {
                    new_value: 3,
                    for_wounds: true,
                    condition: None,
                    mana_color: None,
                    for_card_types: vec![],
                },
            );
        }
        InteractiveSkillPayload::NaturesVengeance => {
            let combat = state.combat.as_ref().ok_or_else(|| {
                ApplyError::InternalError("ReturnNaturesVengeance: no combat".into())
            })?;

            let eligible: Vec<String> = combat
                .enemies
                .iter()
                .filter(|e| {
                    !e.is_defeated
                        && !e.is_summoner_hidden
                        && mk_data::enemies::get_enemy(e.enemy_id.as_str()).is_some_and(|def| {
                            !combat_resolution::has_ability(def, EnemyAbilityType::Summon)
                                && !combat_resolution::has_ability(
                                    def,
                                    EnemyAbilityType::SummonGreen,
                                )
                        })
                })
                .map(|e| e.instance_id.as_str().to_string())
                .collect();

            match eligible.len() {
                0 => {} // No eligible → benefit fizzles
                1 => {
                    apply_natures_vengeance_effects(state, player_idx, &eligible[0]);
                }
                count => {
                    super::set_skill_placeholder_choice(
                        state,
                        player_idx,
                        skill_id,
                        count,
                        ChoiceResolution::NaturesVengeanceTarget {
                            eligible_enemy_ids: eligible,
                            is_return: true,
                        },
                    );
                }
            }
        }
        InteractiveSkillPayload::ManaEnhancement { marked_color } => {
            state.players[player_idx].pure_mana.push(ManaToken {
                color: ManaColor::from(marked_color),
                source: ManaTokenSource::Effect,
                cannot_power_spells: false,
            });
        }
        InteractiveSkillPayload::SourceOpening => {
            skills::push_skill_modifier(
                state,
                player_idx,
                skill_id,
                ModifierDuration::Turn,
                ModifierScope::SelfScope,
                ModifierEffect::RuleOverride {
                    rule: RuleOverride::ExtraSourceDie,
                },
            );
            state
                .pending_source_opening_returns
                .push(ReturnedSourceOpening {
                    owner_id: placement.owner_id,
                    returning_player_id: returner_id,
                    used_die_count_at_return: state.players[player_idx].used_die_ids.len() as u32,
                });
        }
        InteractiveSkillPayload::ManaOverload { .. } => {
            unreachable!("ManaOverload is filtered out by is_manually_returnable()")
        }
    }

    Ok(ApplyResult {
        needs_reenumeration: true,
        game_ended: false,
        events: Vec::new(),
    })
}


// =============================================================================
// Batch 3 skills — Mana Overload, Source Opening, Master of Chaos
// =============================================================================

/// Initialize Master of Chaos wheel position when the skill is acquired.
pub(crate) fn init_master_of_chaos_if_needed(state: &mut GameState, player_idx: usize, skill_id: &SkillId) {
    if skill_id.as_str() == SKILL_KRANG_MASTER_OF_CHAOS {
        let position = roll_master_of_chaos_initial_position(&mut state.rng);
        state.players[player_idx].master_of_chaos_state = Some(MasterOfChaosState {
            position,
            free_rotate_available: false,
        });
    }
}


pub(crate) fn roll_master_of_chaos_initial_position(rng: &mut mk_types::rng::RngState) -> ManaColor {
    const POSITIONS: [ManaColor; 6] = [
        ManaColor::Blue, ManaColor::Green, ManaColor::Black,
        ManaColor::White, ManaColor::Red, ManaColor::Gold,
    ];
    let idx = rng.random_index(POSITIONS.len()).unwrap();
    POSITIONS[idx]
}


const CLOCKWISE: [ManaColor; 6] = [
    ManaColor::Blue, ManaColor::Green, ManaColor::Black,
    ManaColor::White, ManaColor::Red, ManaColor::Gold,
];

pub(crate) fn rotate_clockwise(current: ManaColor) -> ManaColor {
    let idx = CLOCKWISE.iter().position(|&c| c == current).unwrap_or(0);
    CLOCKWISE[(idx + 1) % 6]
}


pub(crate) fn master_of_chaos_effect(position: ManaColor) -> mk_types::effect::CardEffect {
    use mk_types::effect::CardEffect;
    match position {
        ManaColor::Blue => CardEffect::GainBlock { amount: 3, element: Element::Physical },
        ManaColor::Green => CardEffect::GainMove { amount: 1 },
        ManaColor::Black => CardEffect::GainAttack { amount: 1, combat_type: CombatType::Ranged, element: Element::ColdFire },
        ManaColor::White => CardEffect::GainInfluence { amount: 2 },
        ManaColor::Red => CardEffect::GainAttack { amount: 2, combat_type: CombatType::Melee, element: Element::Physical },
        ManaColor::Gold => CardEffect::Choice {
            options: vec![
                CardEffect::GainBlock { amount: 3, element: Element::Physical },
                CardEffect::GainMove { amount: 1 },
                CardEffect::GainAttack { amount: 1, combat_type: CombatType::Ranged, element: Element::ColdFire },
                CardEffect::GainInfluence { amount: 2 },
                CardEffect::GainAttack { amount: 2, combat_type: CombatType::Melee, element: Element::Physical },
            ],
        },
    }
}


/// Mana Overload: choose non-Gold mana color → gain mana → center.
pub(crate) fn apply_mana_overload(
    state: &mut GameState,
    player_idx: usize,
    skill_id: &SkillId,
) -> Result<ApplyResult, ApplyError> {
    use mk_types::effect::CardEffect;
    use mk_types::pending::ChoiceResolution;

    // Build 5 options: GainMana for each non-Gold color
    let options = vec![
        CardEffect::GainMana { color: ManaColor::Red, amount: 1 },
        CardEffect::GainMana { color: ManaColor::Blue, amount: 1 },
        CardEffect::GainMana { color: ManaColor::Green, amount: 1 },
        CardEffect::GainMana { color: ManaColor::White, amount: 1 },
        CardEffect::GainMana { color: ManaColor::Black, amount: 1 },
    ];

    state.players[player_idx].pending.active = Some(ActivePending::Choice(
        mk_types::pending::PendingChoice {
            card_id: None,
            skill_id: Some(skill_id.clone()),
            unit_instance_id: None,
            options,
            continuation: vec![],
            movement_bonus_applied: false,
            resolution: ChoiceResolution::ManaOverloadColorSelect,
        },
    ));

    Ok(ApplyResult { needs_reenumeration: true, game_ended: false, events: Vec::new() })
}


/// Execute Mana Overload color selection.
pub(crate) fn execute_mana_overload_color_select(
    state: &mut GameState,
    player_idx: usize,
    choice_index: usize,
) {
    const COLORS: [ManaColor; 5] = [
        ManaColor::Red, ManaColor::Blue, ManaColor::Green,
        ManaColor::White, ManaColor::Black,
    ];
    let color = COLORS.get(choice_index).copied().unwrap_or(ManaColor::Red);
    let skill_id = SkillId::from(SKILL_TOVAK_MANA_OVERLOAD);

    place_skill_in_center(
        state,
        player_idx,
        &skill_id,
        InteractiveSkillPayload::ManaOverload {
            marked_color: color,
        },
    );
}


/// Source Opening: choose a die to reroll → center.
pub(crate) fn apply_source_opening(
    state: &mut GameState,
    player_idx: usize,
    skill_id: &SkillId,
) -> Result<ApplyResult, ApplyError> {
    use mk_types::pending::ChoiceResolution;

    // Find available dice
    let die_ids: Vec<SourceDieId> = state.source.dice.iter()
        .filter(|die| crate::mana::is_in_source(state, die) && !die.is_depleted)
        .map(|d| d.id.clone())
        .collect();

    if die_ids.is_empty() {
        // No dice to reroll — skip straight to center placement
        place_skill_in_center(
            state,
            player_idx,
            skill_id,
            InteractiveSkillPayload::SourceOpening,
        );
    } else {
        // Index 0 = "Skip", indices 1..=die_ids.len() = die_ids[i - 1]
        super::set_skill_placeholder_choice(
            state,
            player_idx,
            skill_id,
            die_ids.len() + 1,
            ChoiceResolution::SourceOpeningDieSelect { die_ids },
        );
    }

    Ok(ApplyResult { needs_reenumeration: true, game_ended: false, events: Vec::new() })
}


/// Execute Source Opening die selection.
pub(crate) fn execute_source_opening_die_select(
    state: &mut GameState,
    player_idx: usize,
    die_ids: &[SourceDieId],
    choice_index: usize,
    undo: Option<&mut UndoStack>,
) {
    let skill_id = SkillId::from(SKILL_GOLDYX_SOURCE_OPENING);

    // Index 0 is Skip; indices 1..=die_ids.len() correspond to die_ids[choice_index - 1].
    if choice_index > 0 {
        if let Some(die_id) = die_ids.get(choice_index - 1).filter(|id| {
            state.source.dice.iter().any(|die| die.id == **id
                && !die.is_depleted && crate::mana::is_in_source(state, die))
        }) {
            crate::mana::reroll_die(&mut state.source, die_id, state.time_of_day, &mut state.rng);
            if let Some(stack) = undo {
                stack.set_checkpoint();
            }
        }
    }

    place_skill_in_center(
        state,
        player_idx,
        &skill_id,
        InteractiveSkillPayload::SourceOpening,
    );
}


/// Master of Chaos: rotate wheel 1 step, apply effect.
pub(crate) fn apply_master_of_chaos(
    state: &mut GameState,
    player_idx: usize,
    skill_id: &SkillId,
    undo_stack: &mut UndoStack,
) -> Result<ApplyResult, ApplyError> {
    use mk_types::pending::ChoiceResolution;

    let current_pos = state.players[player_idx].master_of_chaos_state
        .as_ref()
        .map(|s| s.position)
        .unwrap_or(ManaColor::Blue);

    let new_pos = rotate_clockwise(current_pos);

    state.players[player_idx].master_of_chaos_state = Some(MasterOfChaosState {
        position: new_pos,
        free_rotate_available: false,
    });

    let effect = master_of_chaos_effect(new_pos);

    // Resolve via shared continuation runner (Gold position overrides resolution)
    effect_queue::continuation::run_effect(
        state,
        player_idx,
        effect_queue::QueuedEffect {
            effect,
            source_card_id: None,
        },
        Vec::new(),
        effect_queue::continuation::PendingChoiceAttribution::skill(skill_id.clone())
            .with_resolution(ChoiceResolution::MasterOfChaosGoldChoice),
        Some(undo_stack),
    );

    Ok(ApplyResult { needs_reenumeration: true, game_ended: false, events: Vec::new() })
}


/// Resolve Source Opening reroll choice at end-of-turn.
pub(crate) fn apply_resolve_source_opening_reroll(
    state: &mut GameState,
    player_idx: usize,
    reroll: bool,
) -> Result<ApplyResult, ApplyError> {
    let pending = state.players[player_idx].pending.active.take();
    let die_id = match pending {
        Some(ActivePending::SourceOpeningReroll { die_id }) => die_id,
        other => {
            state.players[player_idx].pending.active = other;
            return Err(ApplyError::InternalError("No SourceOpeningReroll pending".into()));
        }
    };

    if !crate::mana::return_source_opening_die(state, player_idx, &die_id, reroll) {
        state.players[player_idx].pending.active = Some(ActivePending::SourceOpeningReroll { die_id });
        return Err(ApplyError::InternalError("Source Opening die is no longer held".into()));
    }

    // Resume end-turn flow using the shared EndTurnResult mapper so TurnStarted,
    // RoundEnded, GameEnded, and follow-up pending choices propagate faithfully.
    crate::action_pipeline::end_turn_result_to_apply(
        crate::end_turn::end_turn(state, player_idx),
        state,
    )
}

