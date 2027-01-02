//! Interactive skills: prayer of weather, ritual of pain, nature's vengeance,
//! return interactive skill, master of chaos, mana overload, source opening.
//!
//! Unreturned center occupancy lives explicitly in `GameState::interactive_skill_center`
//! keyed by `(skill_id, owner_id)` with per-placement `placement_turn` and typed
//! `InteractiveSkillPayload`, while post-return Source Opening end-of-turn settlement
//! lives in `GameState::pending_source_opening_returns`.

use mk_data::cards::CARD_WOUND;
use mk_data::skills::{
    NATURES_VENGEANCE_ATTACK_REDUCTION, SKILL_ARYTHEA_RITUAL_OF_PAIN,
    SKILL_BRAEVALAR_NATURES_VENGEANCE, SKILL_GOLDYX_SOURCE_OPENING, SKILL_KRANG_MASTER_OF_CHAOS,
    SKILL_TOVAK_MANA_OVERLOAD, WOLFS_HOWL_ARMOR_REDUCTION, WOLFS_HOWL_ATTACK_REDUCTION,
};
use mk_types::enums::*;
use mk_types::ids::{PlayerId, SkillId, SourceDieId};
use mk_types::pending::ActivePending;
use mk_types::state::*;

use crate::{combat_resolution, effect_queue};
use crate::undo::UndoStack;

use crate::action_result::{ApplyError, ApplyResult};
use super::activation as skills;


// =============================================================================
// Interactive skill center lifecycle helpers
// =============================================================================

/// Place an interactive skill in the center: flip face-down and upsert explicit placement
/// with per-placement `placement_turn`.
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

    // Guarantee at most one placement per (skill_id, owner_id).
    state
        .interactive_skill_center
        .retain(|p| !(p.skill_id == *skill_id && p.owner_id == owner_id));

    state.interactive_skill_center.push(InteractiveSkillPlacement {
        skill_id: skill_id.clone(),
        owner_id,
        placement_turn: state.turn_number,
        payload,
    });
}

/// Uniform cooperative/solo eligibility shared by `ReturnInteractiveSkill` and `ManaOverload`.
/// - Multiplayer (`players.len() > 1`): any player other than the owner.
/// - Solo (`players.len() == 1`): the owner on the next turn only (`turn == placement_turn + 1`).
pub(crate) fn is_center_placement_usable_by(
    state: &GameState,
    placement: &InteractiveSkillPlacement,
    player_id: &PlayerId,
) -> bool {
    if state.players.len() == 1 {
        placement.owner_id == *player_id
            && state.turn_number == placement.placement_turn.saturating_add(1)
    } else {
        placement.owner_id != *player_id
            && !crate::teams::are_teammates(state, &placement.owner_id, player_id)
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

/// Combat-ownership gate for returning combat-scoped enemy-targeting interactive skills
/// (*Nature's Vengeance* and *Howl of the Pack*):
/// - In PvP combat, only the active combatant outside `DefenderAttendance` may return it.
/// - In cooperative assault (`enemy_assignments.is_some()`), only assigned assault participants may return it.
/// - Otherwise, only the turn/combat owner (`turn_owner_player_id`, covering solo next-turn,
///   multiplayer active-turn combat, Volkare defenders, and Ghostly Attack defenders) may return it.
fn can_return_combat_interactive_skill(state: &GameState, player_id: &PlayerId) -> bool {
    if let Some(pvp) = state.pvp_combat.as_deref() {
        return pvp.phase != PvpCombatPhase::DefenderAttendance
            && crate::pvp::pvp_active_player_id(pvp) == player_id;
    }
    let Some(combat) = state.combat.as_ref() else {
        return false;
    };
    if let Some(assignments) = &combat.enemy_assignments {
        assignments.contains_key(player_id.as_str())
    } else {
        crate::legal_actions::turn_owner_player_id(state) == Some(player_id)
    }
}

/// Whether `player_idx` currently has at least one valid target for *Nature's Vengeance*
/// (an unwounded opponent unit in PvP, or a non-summoner active faced enemy in PvE).
pub(crate) fn has_natures_vengeance_target(state: &GameState, player_idx: usize) -> bool {
    if let Some(pvp) = state.pvp_combat.as_deref() {
        crate::pvp::pvp_has_any_unwounded_opponent_unit(state, pvp, player_idx)
    } else {
        let player_id = state.players[player_idx].id.as_str();
        state.combat.as_ref().is_some_and(|combat| {
            natures_vengeance_eligible_enemies(combat, player_id)
                .next()
                .is_some()
        })
    }
}

/// Full manual-return eligibility predicate for a center placement: combines the end-of-round
/// final-turn gate, manual returnability, combat requirement, and cooperative/solo ownership window.
pub(crate) fn is_center_placement_returnable_by(
    state: &GameState,
    placement: &InteractiveSkillPlacement,
    player_id: &PlayerId,
) -> bool {
    let combat_ok = match placement.payload {
        InteractiveSkillPayload::WolfsHowl => {
            can_return_combat_interactive_skill(state, player_id)
        }
        InteractiveSkillPayload::NaturesVengeance => {
            can_return_combat_interactive_skill(state, player_id)
                && state
                    .players
                    .iter()
                    .position(|p| p.id == *player_id)
                    .is_some_and(|idx| has_natures_vengeance_target(state, idx))
        }
        InteractiveSkillPayload::PrayerOfWeather
        | InteractiveSkillPayload::RitualOfPain
        | InteractiveSkillPayload::ManaEnhancement { .. }
        | InteractiveSkillPayload::SourceOpening
        | InteractiveSkillPayload::ManaOverload { .. } => true,
    };
    can_player_return_interactive_skills(state, player_id)
        && placement.payload.is_manually_returnable()
        && (!placement.payload.requires_combat_to_return() || crate::pvp::is_in_any_combat(state))
        && combat_ok
        && is_center_placement_usable_by(state, placement, player_id)
}

/// Bonus added by Mana Overload to one resolved numerical Move/Influence/Attack/Block effect.
pub(crate) const MANA_OVERLOAD_BONUS: u32 = 4;

fn find_usable_mana_overload_idx(
    state: &GameState,
    player_idx: usize,
    consumed_color: ManaColor,
) -> Option<usize> {
    let player_id = &state.players[player_idx].id;
    state.interactive_skill_center.iter().position(|p| {
        matches!(
            p.payload,
            InteractiveSkillPayload::ManaOverload { marked_color } if marked_color == consumed_color
        ) && is_center_placement_usable_by(state, p, player_id)
    })
}

/// Return whether an eligible `ManaOverload` placement in the center matches `consumed_color`.
pub(crate) fn has_usable_mana_overload_for_player(
    state: &GameState,
    player_idx: usize,
    consumed_color: ManaColor,
) -> bool {
    find_usable_mana_overload_idx(state, player_idx, consumed_color).is_some()
}

/// Return the first mana color paid for a card that matches an eligible `ManaOverload` placement.
/// Stops at the first match so at most one Overload triggers per card play (duplicate-hero safety).
pub(crate) fn find_matching_mana_overload_color(
    state: &GameState,
    player_idx: usize,
    payment: &mk_types::pending::CardManaPayment,
) -> Option<ManaColor> {
    payment
        .sources()
        .map(mk_types::pending::CardManaSource::color)
        .find(|&color| has_usable_mana_overload_for_player(state, player_idx, color))
}

/// Auto-trigger and consume an eligible `ManaOverload` center placement matching `consumed_color`.
pub(crate) fn consume_mana_overload_for_player(
    state: &mut GameState,
    player_idx: usize,
    consumed_color: ManaColor,
) -> bool {
    let Some(idx) = find_usable_mana_overload_idx(state, player_idx, consumed_color) else {
        return false;
    };
    state.interactive_skill_center.remove(idx);
    true
}

/// Remove all center placements matching `should_expire`.
fn expire_interactive_skills_where(
    state: &mut GameState,
    mut should_expire: impl FnMut(&InteractiveSkillPlacement) -> bool,
) {
    state.interactive_skill_center.retain(|p| !should_expire(p));
}

/// Expire all center placements owned by `player_id`.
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

/// Clear all remaining center placements and unsettled
/// Source Opening returns at round end or terminal game end, expiring any Turn-duration modifiers
/// held by unsettled returners so allowances such as `ExtraSourceDie` cannot leak into the next round.
pub(crate) fn clear_interactive_skill_center_for_round(state: &mut GameState) {
    for entry in &state.pending_source_opening_returns {
        crate::modifiers::expire_modifiers_turn_end(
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


/// Undefeated, non-hidden, player-targetable combat enemy predicate shared by
/// Nature's Vengeance and Howl of the Pack.
fn is_targetable_active_enemy(enemy: &CombatEnemy) -> bool {
    !enemy.is_defeated
        && !enemy.is_summoner_hidden
        && combat_resolution::is_targetable_by_player_effects(enemy)
}

/// Nature's Vengeance / Howl of the Pack Attack -1 eligible enemies for `player_id`:
/// undefeated, non-hidden, player-targetable enemies faced by `player_id` excluding summoners.
pub(crate) fn natures_vengeance_eligible_enemies<'a>(
    combat: &'a CombatState,
    player_id: &'a str,
) -> impl Iterator<Item = &'a CombatEnemy> {
    combat.enemies.iter().filter(move |e| {
        is_targetable_active_enemy(e)
            && combat_resolution::player_faces_enemy(combat, player_id, e)
            && combat_resolution::enemy_definition(e)
                .is_some_and(|def| !combat_resolution::is_summoner(def))
    })
}

/// Howl of the Pack Armor -1 eligible enemies for `player_id`: undefeated, non-hidden,
/// player-targetable enemies faced by `player_id` excluding ArcaneImmunity.
fn wolfs_howl_armor_eligible_enemies<'a>(
    combat: &'a CombatState,
    player_id: &'a str,
) -> impl Iterator<Item = &'a CombatEnemy> {
    combat.enemies.iter().filter(move |e| {
        is_targetable_active_enemy(e)
            && combat_resolution::player_faces_enemy(combat, player_id, e)
            && combat_resolution::enemy_definition(e).is_some_and(|def| {
                !combat_resolution::has_ability(def, EnemyAbilityType::ArcaneImmunity)
            })
    })
}

/// Shared target and attack-index resolution for both initial Nature's Vengeance
/// activation (`is_return = false`) and returning it from the center (`is_return = true`).
fn resolve_natures_vengeance_combat(
    state: &mut GameState,
    player_idx: usize,
    skill_id: &SkillId,
    is_return: bool,
) -> Result<(), ApplyError> {
    use mk_types::pending::ChoiceResolution;

    let eligible: Vec<String> = if let Some(pvp) = state.pvp_combat.as_deref() {
        let opp_idx = crate::pvp::pvp_opponent_idx(pvp, player_idx).ok_or_else(|| {
            ApplyError::InternalError("Nature's Vengeance: player not in PvP combat".into())
        })?;
        state.players[opp_idx]
            .units
            .iter()
            .filter(|u| !u.wounded)
            .map(|u| u.instance_id.as_str().to_string())
            .collect()
    } else {
        let combat = state.combat.as_ref().ok_or_else(|| {
            ApplyError::InternalError(if is_return {
                "ReturnNaturesVengeance: no combat".into()
            } else {
                "Nature's Vengeance: no combat".into()
            })
        })?;

        let player_id = state.players[player_idx].id.as_str();
        natures_vengeance_eligible_enemies(combat, player_id)
            .map(|e| e.instance_id.as_str().to_string())
            .collect()
    };

    match eligible.len() {
        0 => {} // Fizzle — don't place in center
        1 => {
            resolve_natures_vengeance_on_enemy(
                state,
                player_idx,
                skill_id,
                &eligible[0],
                is_return,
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
                    is_return,
                },
            );
        }
    }

    Ok(())
}

/// Resolve Nature's Vengeance on a chosen enemy: prompt for `attack_index` when the enemy
/// has multiple attacks, or apply directly (and place in center if `!is_return`) otherwise.
fn resolve_natures_vengeance_on_enemy(
    state: &mut GameState,
    player_idx: usize,
    skill_id: &SkillId,
    enemy_instance_id: &str,
    is_return: bool,
) {
    super::resolve_enemy_attack_index_or_apply(
        state,
        player_idx,
        skill_id,
        enemy_instance_id,
        mk_types::pending::EnemyAttackIndexTarget::NaturesVengeance { is_return },
        |state| {
            apply_natures_vengeance_and_maybe_place(
                state,
                player_idx,
                skill_id,
                enemy_instance_id,
                None,
                is_return,
            );
        },
    );
}

fn apply_natures_vengeance_and_maybe_place(
    state: &mut GameState,
    player_idx: usize,
    skill_id: &SkillId,
    enemy_instance_id: &str,
    attack_index: Option<usize>,
    is_return: bool,
) {
    apply_natures_vengeance_effects(state, player_idx, enemy_instance_id, attack_index);
    if !is_return {
        place_skill_in_center(
            state,
            player_idx,
            skill_id,
            InteractiveSkillPayload::NaturesVengeance,
        );
    }
}

pub(crate) fn apply_natures_vengeance(
    state: &mut GameState,
    player_idx: usize,
    skill_id: &SkillId,
) -> Result<ApplyResult, ApplyError> {
    resolve_natures_vengeance_combat(state, player_idx, skill_id, false)?;
    Ok(ApplyResult { needs_reenumeration: true, game_ended: false, events: Vec::new() })
}


/// Apply Nature's Vengeance effects to a target enemy: Attack -1 (optionally scoped to
/// `attack_index`) + Cumbersome.
pub(crate) fn apply_natures_vengeance_effects(
    state: &mut GameState,
    player_idx: usize,
    enemy_instance_id: &str,
    attack_index: Option<usize>,
) {
    let skill_id = SkillId::from(SKILL_BRAEVALAR_NATURES_VENGEANCE);

    if state.pvp_combat.is_some() {
        crate::pvp::adjust_pvp_unit_pending_attack(
            state,
            &mk_types::ids::UnitInstanceId::from(enemy_instance_id),
            -(NATURES_VENGEANCE_ATTACK_REDUCTION as i32),
            0,
        );
    }

    // Attack -1 modifier
    skills::push_enemy_attack_modifier(
        state,
        player_idx,
        &skill_id,
        enemy_instance_id,
        -(NATURES_VENGEANCE_ATTACK_REDUCTION as i32),
        attack_index.map(|idx| idx as u32),
    );

    if state.pvp_combat.is_none() {
        // GrantEnemyAbility(Cumbersome) modifier (PvE only)
        skills::push_skill_modifier(
            state,
            player_idx,
            &skill_id,
            mk_types::modifier::ModifierDuration::Combat,
            mk_types::modifier::ModifierScope::OneEnemy {
                enemy_id: enemy_instance_id.to_string(),
            },
            mk_types::modifier::ModifierEffect::GrantEnemyAbility {
                ability: EnemyAbilityType::Cumbersome,
            },
        );
    }
}


/// Execute Nature's Vengeance target resolution (from enemy choice).
pub(crate) fn execute_natures_vengeance_target(
    state: &mut GameState,
    player_idx: usize,
    skill_id: &SkillId,
    eligible_enemy_ids: &[String],
    choice_index: usize,
    is_return: bool,
) {
    if let Some(enemy_id) = eligible_enemy_ids.get(choice_index) {
        resolve_natures_vengeance_on_enemy(state, player_idx, skill_id, enemy_id, is_return);
    }
}


/// Execute Nature's Vengeance attack index resolution (multi-attack enemy).
pub(crate) fn execute_natures_vengeance_attack_index(
    state: &mut GameState,
    player_idx: usize,
    skill_id: &SkillId,
    enemy_instance_id: &str,
    choice_index: usize,
    is_return: bool,
) {
    apply_natures_vengeance_and_maybe_place(
        state,
        player_idx,
        skill_id,
        enemy_instance_id,
        Some(choice_index),
        is_return,
    );
}


/// Return an interactive skill from the center to its owner, giving the returner a benefit.
pub(crate) fn apply_return_interactive_skill(
    state: &mut GameState,
    player_idx: usize,
    skill_id: &SkillId,
) -> Result<ApplyResult, ApplyError> {
    use mk_types::modifier::*;

    if !crate::legal_actions::can_execute_return_interactive_skill(state, player_idx) {
        return Err(ApplyError::InternalError(format!(
            "ReturnInteractiveSkill: not legal for player {player_idx} in current turn/pending state"
        )));
    }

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
            super::activation::push_wound_sideways_modifiers(state, player_idx, skill_id, 3);
        }
        InteractiveSkillPayload::NaturesVengeance => {
            resolve_natures_vengeance_combat(state, player_idx, skill_id, true)?;
        }
        InteractiveSkillPayload::WolfsHowl => {
            resolve_wolfs_howl_return(state, player_idx, skill_id)?;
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
/// Returns `true` when `state.rng` was consumed to roll the initial position.
pub(crate) fn init_master_of_chaos_if_needed(
    state: &mut GameState,
    player_idx: usize,
    skill_id: &SkillId,
) -> bool {
    if skill_id.as_str() == SKILL_KRANG_MASTER_OF_CHAOS {
        let position = roll_master_of_chaos_initial_position(&mut state.rng);
        state.players[player_idx].master_of_chaos_state = Some(MasterOfChaosState {
            position,
            free_rotate_available: false,
        });
        return true;
    }
    false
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

    // Find available dice (including depleted dice, which can be rerolled to change color)
    let die_ids: Vec<SourceDieId> = state
        .source
        .dice
        .iter()
        .filter(|die| {
            crate::mana::is_in_source(state, die)
                && !crate::mana::is_gold_die_reroll_or_reset_blocked(state, die)
        })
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
            state
                .source
                .dice
                .iter()
                .any(|die| {
                    die.id == **id
                        && crate::mana::is_in_source(state, die)
                        && !crate::mana::is_gold_die_reroll_or_reset_blocked(state, die)
                })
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


/// Master of Chaos free turn-start clockwise advance (no bonus effect, does not consume skill cooldown).
pub(crate) fn apply_rotate_master_of_chaos_free(
    state: &mut GameState,
    player_idx: usize,
) -> Result<ApplyResult, ApplyError> {
    if state.players[player_idx].pending.has_active()
        || !crate::legal_actions::turn_options::can_rotate_master_of_chaos_free(state, player_idx)
    {
        return Err(ApplyError::InternalError(
            "Master of Chaos free rotation is not available right now".into(),
        ));
    }
    let moc = state.players[player_idx]
        .master_of_chaos_state
        .as_mut()
        .ok_or_else(|| ApplyError::InternalError("Player has no Master of Chaos state".into()))?;
    moc.position = rotate_clockwise(moc.position);
    moc.free_rotate_available = false;

    Ok(ApplyResult {
        needs_reenumeration: true,
        game_ended: false,
        events: Vec::new(),
    })
}


/// Grant the skill owner a crystal for the settled basic Source die and open
/// the returner's `SourceOpeningReroll` prompt for that die.
pub(crate) fn settle_source_opening_die(
    state: &mut GameState,
    player_idx: usize,
    owner_id: &PlayerId,
    die_id: SourceDieId,
    color: BasicManaColor,
) {
    if let Some(owner_idx) = state.players.iter().position(|p| p.id == *owner_id) {
        effect_queue::gain_crystal_color(state, owner_idx, color);
    }
    state.players[player_idx].pending.active =
        Some(ActivePending::SourceOpeningReroll { die_id });
}

/// Resolve Source Opening extra-die choice at end-of-turn when 2+ distinct
/// basic-color Source dice were spent.
pub(crate) fn apply_resolve_source_opening_die_choice(
    state: &mut GameState,
    player_idx: usize,
    choice_index: usize,
) -> Result<ApplyResult, ApplyError> {
    let (owner_id, chosen) = match &state.players[player_idx].pending.active {
        Some(ActivePending::SourceOpeningDieChoice { owner_id, options }) => {
            let Some(option) = options.get(choice_index) else {
                return Err(ApplyError::InternalError(
                    "SourceOpeningDieChoice: invalid choice index".into(),
                ));
            };
            if crate::mana::source_opening_die_basic_color(state, player_idx, &option.die_id)
                != Some(option.color)
            {
                return Err(ApplyError::InternalError(
                    "SourceOpeningDieChoice: selected die is no longer eligible".into(),
                ));
            }
            (owner_id.clone(), option.clone())
        }
        _ => {
            return Err(ApplyError::InternalError(
                "No SourceOpeningDieChoice pending".into(),
            ));
        }
    };

    settle_source_opening_die(state, player_idx, &owner_id, chosen.die_id, chosen.color);

    Ok(ApplyResult {
        needs_reenumeration: true,
        game_ended: false,
        events: Vec::new(),
    })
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

// =============================================================================
// Howl of the Pack (Wolf's Howl) — Lost Legion co-op interactive skill
// =============================================================================

/// Howl of the Pack: play 1 card sideways as 4 + empty command slots (outside
/// interaction), then place in center.
pub(crate) fn apply_wolfs_howl(
    state: &mut GameState,
    player_idx: usize,
    skill_id: &SkillId,
) -> Result<ApplyResult, ApplyError> {
    use mk_types::modifier::{ModifierDuration, ModifierEffect, ModifierScope, SidewaysCondition};

    let player = &state.players[player_idx];
    let empty_slots =
        crate::commerce::player_command_slots(player).saturating_sub(player.units.len()) as u32;
    let value = 4 + empty_slots;
    let group = skills::next_sideways_activation_group(state);

    skills::push_skill_modifier(
        state,
        player_idx,
        skill_id,
        ModifierDuration::Turn,
        ModifierScope::SelfScope,
        ModifierEffect::SidewaysValue {
            new_value: value,
            for_wounds: false,
            condition: Some(SidewaysCondition::NotInteracting),
            mana_color: None,
            for_card_types: vec![],
            activation_group: Some(group),
        },
    );

    place_skill_in_center(
        state,
        player_idx,
        skill_id,
        InteractiveSkillPayload::WolfsHowl,
    );

    Ok(ApplyResult {
        needs_reenumeration: true,
        game_ended: false,
        events: Vec::new(),
    })
}

fn apply_wolfs_howl_armor_reduction(
    state: &mut GameState,
    player_idx: usize,
    skill_id: &SkillId,
    enemy_instance_id: &str,
) {
    skills::push_enemy_armor_modifier(
        state,
        player_idx,
        skill_id,
        enemy_instance_id,
        -(WOLFS_HOWL_ARMOR_REDUCTION as i32),
        1,
    );
}

fn resolve_wolfs_howl_return(
    state: &mut GameState,
    player_idx: usize,
    skill_id: &SkillId,
) -> Result<(), ApplyError> {
    use mk_types::pending::ChoiceResolution;

    let armor_eligible: Vec<String> = if let Some(pvp) = state.pvp_combat.as_deref() {
        let opp_idx = crate::pvp::pvp_opponent_idx(pvp, player_idx).ok_or_else(|| {
            ApplyError::InternalError("ReturnWolfsHowl: player not in PvP combat".into())
        })?;
        state.players[opp_idx]
            .units
            .iter()
            .filter(|u| !u.wounded)
            .map(|u| u.instance_id.as_str().to_string())
            .collect()
    } else {
        let player_id = state.players[player_idx].id.as_str();
        let combat = state
            .combat
            .as_ref()
            .ok_or_else(|| ApplyError::InternalError("ReturnWolfsHowl: no combat".into()))?;
        wolfs_howl_armor_eligible_enemies(combat, player_id)
            .map(|e| e.instance_id.as_str().to_string())
            .collect()
    };

    match armor_eligible.len() {
        0 => resolve_wolfs_howl_attack_step(state, player_idx, skill_id),
        1 => {
            apply_wolfs_howl_armor_reduction(state, player_idx, skill_id, &armor_eligible[0]);
            resolve_wolfs_howl_attack_step(state, player_idx, skill_id);
        }
        count => {
            super::set_skill_placeholder_choice(
                state,
                player_idx,
                skill_id,
                count,
                ChoiceResolution::WolfsHowlArmorTarget {
                    eligible_enemy_ids: armor_eligible,
                },
            );
        }
    }

    Ok(())
}

fn resolve_wolfs_howl_attack_step(
    state: &mut GameState,
    player_idx: usize,
    skill_id: &SkillId,
) {
    use mk_types::pending::ChoiceResolution;

    let attack_eligible: Vec<String> = if let Some(pvp) = state.pvp_combat.as_deref() {
        let Some(opp_idx) = crate::pvp::pvp_opponent_idx(pvp, player_idx) else {
            return;
        };
        state.players[opp_idx]
            .units
            .iter()
            .filter(|u| !u.wounded)
            .map(|u| u.instance_id.as_str().to_string())
            .collect()
    } else {
        let player_id = state.players[player_idx].id.as_str();
        let Some(combat) = state.combat.as_ref() else {
            return;
        };
        natures_vengeance_eligible_enemies(combat, player_id)
            .map(|e| e.instance_id.as_str().to_string())
            .collect()
    };

    match attack_eligible.len() {
        0 => {}
        1 => resolve_wolfs_howl_attack_on_enemy(state, player_idx, skill_id, &attack_eligible[0]),
        count => {
            super::set_skill_placeholder_choice(
                state,
                player_idx,
                skill_id,
                count,
                ChoiceResolution::WolfsHowlAttackTarget {
                    eligible_enemy_ids: attack_eligible,
                },
            );
        }
    }
}

fn resolve_wolfs_howl_attack_on_enemy(
    state: &mut GameState,
    player_idx: usize,
    skill_id: &SkillId,
    enemy_instance_id: &str,
) {
    super::resolve_enemy_attack_index_or_apply(
        state,
        player_idx,
        skill_id,
        enemy_instance_id,
        mk_types::pending::EnemyAttackIndexTarget::WolfsHowl,
        |state| {
            if state.pvp_combat.is_some() {
                crate::pvp::adjust_pvp_unit_pending_attack(
                    state,
                    &mk_types::ids::UnitInstanceId::from(enemy_instance_id),
                    -(WOLFS_HOWL_ATTACK_REDUCTION as i32),
                    0,
                );
            }
            skills::push_enemy_attack_modifier(
                state,
                player_idx,
                skill_id,
                enemy_instance_id,
                -(WOLFS_HOWL_ATTACK_REDUCTION as i32),
                None,
            );
        },
    );
}

pub(crate) fn execute_wolfs_howl_armor_target(
    state: &mut GameState,
    player_idx: usize,
    skill_id: &SkillId,
    eligible_enemy_ids: &[String],
    choice_index: usize,
) {
    if let Some(enemy_id) = eligible_enemy_ids.get(choice_index) {
        apply_wolfs_howl_armor_reduction(state, player_idx, skill_id, enemy_id);
        resolve_wolfs_howl_attack_step(state, player_idx, skill_id);
    }
}

pub(crate) fn execute_wolfs_howl_attack_target(
    state: &mut GameState,
    player_idx: usize,
    skill_id: &SkillId,
    eligible_enemy_ids: &[String],
    choice_index: usize,
) {
    if let Some(enemy_id) = eligible_enemy_ids.get(choice_index) {
        resolve_wolfs_howl_attack_on_enemy(state, player_idx, skill_id, enemy_id);
    }
}

pub(crate) fn execute_wolfs_howl_attack_index(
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
        -(WOLFS_HOWL_ATTACK_REDUCTION as i32),
        Some(choice_index as u32),
    );
}

