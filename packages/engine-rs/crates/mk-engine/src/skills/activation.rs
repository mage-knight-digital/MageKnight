//! Skill application: use_skill dispatcher, sideways skills, and modifier infrastructure.

use mk_data::cards::CARD_WOUND;
use mk_data::skills::{
    SKILL_ARYTHEA_INVOCATION, SKILL_ARYTHEA_POLARIZATION, SKILL_ARYTHEA_POWER_OF_PAIN,
    SKILL_ARYTHEA_RITUAL_OF_PAIN, SKILL_BRAEVALAR_FORKED_LIGHTNING,
    SKILL_BRAEVALAR_NATURES_VENGEANCE, SKILL_BRAEVALAR_REGENERATE, SKILL_BRAEVALAR_SECRET_WAYS,
    SKILL_BRAEVALAR_SHAPESHIFT, SKILL_GOLDYX_FLIGHT, SKILL_GOLDYX_SOURCE_OPENING,
    SKILL_GOLDYX_UNIVERSAL_POWER,
    SKILL_KRANG_ARCANE_DISGUISE, SKILL_KRANG_BATTLE_FRENZY, SKILL_KRANG_CURSE,
    SKILL_KRANG_MASTER_OF_CHAOS, SKILL_KRANG_PUPPET_MASTER, SKILL_KRANG_REGENERATE,
    SKILL_KRANG_SHAMANIC_RITUAL, SKILL_NOROWAS_PRAYER_OF_WEATHER, SKILL_TOVAK_I_DONT_GIVE_A_DAMN,
    SKILL_TOVAK_MANA_OVERLOAD, SKILL_TOVAK_RESISTANCE_BREAK, SKILL_TOVAK_WHO_NEEDS_MAGIC,
    SKILL_WOLFHAWK_DUELING, SKILL_WOLFHAWK_KNOW_YOUR_PREY, SKILL_WOLFHAWK_TAUNT,
    SKILL_WOLFHAWK_WOLFS_HOWL,
};
use mk_types::enums::*;
use mk_types::ids::SkillId;
use mk_types::state::*;

use crate::effect_queue;
use crate::undo::UndoStack;

use crate::action_result::{ApplyError, ApplyResult};
use super::skills_complex;
use super::skills_interactive;

/// Skills that modify sideways card values — mutually exclusive.
const SIDEWAYS_SKILLS: &[&str] = &[
    SKILL_ARYTHEA_POWER_OF_PAIN,
    SKILL_TOVAK_I_DONT_GIVE_A_DAMN,
    SKILL_TOVAK_WHO_NEEDS_MAGIC,
    SKILL_GOLDYX_UNIVERSAL_POWER,
    SKILL_WOLFHAWK_WOLFS_HOWL,
];

/// Result of resolving one borrowed skill step inside the effect queue.
pub(crate) enum BorrowedSkillStep {
    Applied,
    Skipped,
    PendingSet,
    Decomposed(mk_types::effect::CardEffect),
}


// =============================================================================
// Skill eligibility (shared by UseSkill enumeration & Circlet basic)
// =============================================================================

/// Check if the current game context allows a skill with the given phase restriction.
fn phase_allows_skill(
    restriction: mk_data::skills::SkillPhaseRestriction,
    in_combat: bool,
    combat_phase: Option<CombatPhase>,
    is_interacting: bool,
) -> bool {
    use mk_data::skills::SkillPhaseRestriction;
    match restriction {
        SkillPhaseRestriction::None => true,
        SkillPhaseRestriction::NoCombat => !in_combat,
        SkillPhaseRestriction::CombatOnly => in_combat,
        SkillPhaseRestriction::MeleeAttackOnly => combat_phase == Some(CombatPhase::Attack),
        SkillPhaseRestriction::RangedSiegeOrAttack => matches!(
            combat_phase,
            Some(CombatPhase::RangedSiege) | Some(CombatPhase::Attack)
        ),
        SkillPhaseRestriction::BlockOnly => combat_phase == Some(CombatPhase::Block),
        SkillPhaseRestriction::NotDuringInteraction => !is_interacting,
    }
}

/// Check skill-specific state preconditions for custom-handler skills.
///
/// `excluded_hand_index` optionally hides a hand slot that is currently being
/// evaluated for playability (e.g. Circlet of Proficiency before it leaves hand).
fn is_custom_skill_precondition_met(
    state: &GameState,
    player_idx: usize,
    skill_id: &SkillId,
    excluded_hand_index: Option<usize>,
) -> bool {
    let player = &state.players[player_idx];
    match skill_id.as_str() {
        SKILL_GOLDYX_FLIGHT => {
            !player.flags.contains(PlayerFlags::HAS_TAKEN_ACTION_THIS_TURN)
                && !player.flags.contains(PlayerFlags::IS_INTERACTING)
                && !player.flags.contains(PlayerFlags::IS_RESTING)
                && !player.flags.contains(PlayerFlags::HAS_RESTED_THIS_TURN)
                && !skills_complex::flight_destinations(state, player_idx).is_empty()
        }
        SKILL_GOLDYX_UNIVERSAL_POWER => universal_power_colors(state, player_idx)
            .next()
            .is_some(),
        SKILL_KRANG_REGENERATE | SKILL_BRAEVALAR_REGENERATE => {
            let has_wound = player.hand.iter().enumerate().any(|(idx, c)| {
                excluded_hand_index != Some(idx) && c.as_str() == CARD_WOUND
            });
            if !has_wound {
                return false;
            }
            !skills_complex::regenerate_sources(state, player_idx).is_empty()
        }
        SKILL_WOLFHAWK_DUELING => {
            if let Some(pvp) = state.pvp_combat.as_deref() {
                pvp.sub_phase == PvpSubPhase::Block && pvp.pending_attack.is_some()
            } else {
                state.combat.as_ref().is_some_and(|combat| {
                    combat.enemies.iter().any(|e| {
                        crate::combat_resolution::is_eligible_dueling_target(
                            combat,
                            e,
                            &player.id,
                            &state.active_modifiers,
                        )
                    })
                })
            }
        }
        SKILL_ARYTHEA_INVOCATION => skills_complex::has_invocation_options(
            state,
            player_idx,
            excluded_hand_index,
        ),
        SKILL_ARYTHEA_POLARIZATION => skills_complex::has_polarization_options(state, player_idx),
        SKILL_KRANG_CURSE => {
            if let Some(pvp) = state.pvp_combat.as_deref() {
                crate::pvp::pvp_has_any_unwounded_opponent_unit(state, pvp, player_idx)
                    && !(pvp.phase == PvpCombatPhase::RangedSiege
                        && crate::pvp::is_pvp_fortified_for_player(state, pvp, player_idx))
            } else {
                state.combat.as_ref().is_some_and(|combat| {
                    skills_complex::curse_eligible_enemies(state, player_idx, combat)
                        .next()
                        .is_some()
                })
            }
        }
        SKILL_BRAEVALAR_FORKED_LIGHTNING => {
            if state.pvp_combat.is_some() {
                !crate::pvp::is_pvp_ranged_blocked(state, player_idx)
            } else {
                state.combat.as_ref().is_some_and(|combat| {
                    skills_complex::forked_lightning_eligible_enemies(combat, player.id.as_str(), &[])
                        .next()
                        .is_some()
                })
            }
        }
        SKILL_WOLFHAWK_KNOW_YOUR_PREY => {
            if state.pvp_combat.is_some() {
                !crate::pvp::pvp_know_your_prey_targets(state, player_idx).is_empty()
            } else {
                state.combat.as_ref().is_some_and(|combat| {
                    skills_complex::know_your_prey_targets(combat, player.id.as_str())
                        .next()
                        .is_some()
                })
            }
        }
        SKILL_KRANG_PUPPET_MASTER => {
            !player.keepable_enemy_tokens.is_empty()
                || skills_complex::puppet_master_can_expend(state, player_idx)
        }
        SKILL_BRAEVALAR_SHAPESHIFT => {
            skills_complex::has_shapeshift_eligible_cards_excluding(
                state,
                player_idx,
                excluded_hand_index,
            )
        }
        SKILL_TOVAK_RESISTANCE_BREAK | SKILL_WOLFHAWK_TAUNT => {
            state.pvp_combat.as_deref().is_none_or(|pvp| {
                crate::pvp::pvp_has_any_unwounded_opponent_unit(state, pvp, player_idx)
            })
        }
        SKILL_BRAEVALAR_NATURES_VENGEANCE => {
            super::skills_interactive::has_natures_vengeance_target(state, player_idx)
        }
        _ => true,
    }
}

/// Whether `player` is currently locked out of activating or borrowing another
/// Motivation skill until the end of their current/next turn.
pub(crate) fn has_motivation_lockout(player: &PlayerState) -> bool {
    player
        .skill_cooldowns
        .active_until_next_turn
        .iter()
        .any(|id| mk_data::skills::is_motivation_skill(id.as_str()))
}

/// Check phase, motivation lockout, sideways exclusivity, preconditions, and
/// interaction gating for a skill (ignoring the player's own cooldown/flip state).
pub(crate) fn is_skill_usable_in_context(
    state: &GameState,
    player_idx: usize,
    skill_id: &SkillId,
    def: &mk_data::skills::SkillDefinition,
    excluded_hand_index: Option<usize>,
) -> bool {
    use mk_types::modifier::ModifierSource;

    let player = &state.players[player_idx];
    let combat_phase = crate::pvp::combat_phase_for_state(state);
    let in_combat = combat_phase.is_some();
    let is_interacting = crate::card_play::is_player_interacting(player);

    // This restriction also applies when borrowing a skill through Circlet.
    if !crate::pvp::can_player_activate_skill(state, player_idx, def) {
        return false;
    }
    if matches!(def.usage_type, mk_data::skills::SkillUsageType::OncePerTurn)
        && player.flags.contains(PlayerFlags::IS_OUT_OF_TURN_LIMITED_COMBAT)
    {
        return false;
    }

    // Motivation per-player lockout ("cannot use another Motivation skill until
    // the end of your next turn" — scoped strictly to this player, never other players).
    if def.is_motivation && has_motivation_lockout(player) {
        return false;
    }

    // Phase restriction check
    if !phase_allows_skill(def.phase_restriction, in_combat, combat_phase, is_interacting) {
        return false;
    }

    // Sideways skills mutual exclusivity: can't activate if another sideways skill
    // already has an active SidewaysValue modifier for this player (ignoring
    // non-sideways leftovers such as Who Needs Magic's SourceBlocked).
    if SIDEWAYS_SKILLS.contains(&skill_id.as_str()) {
        let has_conflict = state.active_modifiers.iter().any(|m| {
            crate::modifiers::modifier_applies_to_player(m, &player.id)
                && matches!(m.effect, mk_types::modifier::ModifierEffect::SidewaysValue { .. })
                && matches!(&m.source, ModifierSource::Skill { skill_id: sid, .. }
                    if SIDEWAYS_SKILLS.contains(&sid.as_str()) && *sid != *skill_id)
        });
        if has_conflict {
            return false;
        }
    }

    // Skill-specific preconditions
    if !is_custom_skill_precondition_met(state, player_idx, skill_id, excluded_hand_index) {
        return false;
    }

    // Battle Frenzy only produces melee attack (usable in Attack phase, or in Ranged/Siege
    // when AddSiegeToAttacks mirrors melee attacks to siege).
    if skill_id.as_str() == SKILL_KRANG_BATTLE_FRENZY
        && !crate::combat::phase_allows_melee_attack(state, player_idx)
    {
        return false;
    }

    // Suppress influence-only skills when player is not interacting (same as cards).
    // Arcane Disguise is exempt because its IgnoreReputation option is usable outside
    // interaction (pending-choice enumeration hides its Influence option when not interacting).
    if !is_interacting
        && !crate::faction_scenarios::can_use_influence_for_explore(state, player_idx)
        && !crate::commerce::has_active_learning_discount(state, player_idx)
        && skill_id.as_str() != SKILL_KRANG_ARCANE_DISGUISE
    {
        if let Some(ref effect) = def.effect {
            if crate::legal_actions::cards::is_influence_only(effect) {
                return false;
            }
        }
    }

    true
}

/// Check whether a skill can be borrowed right now via Circlet of Proficiency (basic).
pub(crate) fn can_borrow_skill(
    state: &GameState,
    player_idx: usize,
    skill_id: &SkillId,
    excluded_hand_index: Option<usize>,
) -> bool {
    use mk_data::skills::{get_skill, SkillUsageType};

    let Some(def) = get_skill(skill_id.as_str()) else {
        return false;
    };
    if !matches!(
        def.usage_type,
        SkillUsageType::OncePerTurn | SkillUsageType::OncePerRound
    ) || def.effect.is_none()
    {
        return false;
    }
    is_skill_usable_in_context(state, player_idx, skill_id, &def, excluded_hand_index)
}

/// Dispatch non-interactive custom skill handlers shared by `apply_use_skill`
/// and borrowed Circlet executions. Returns `None` for standard data-driven skills
/// and for interactive/special skills handled separately.
fn dispatch_non_interactive_custom_skill(
    state: &mut GameState,
    player_idx: usize,
    skill_id: &SkillId,
    undo: Option<&mut UndoStack>,
) -> Option<Result<ApplyResult, ApplyError>> {
    match skill_id.as_str() {
        SKILL_ARYTHEA_POWER_OF_PAIN => Some(apply_power_of_pain(state, player_idx, skill_id)),
        SKILL_TOVAK_I_DONT_GIVE_A_DAMN => {
            Some(apply_i_dont_give_a_damn(state, player_idx, skill_id))
        }
        SKILL_TOVAK_WHO_NEEDS_MAGIC => Some(apply_who_needs_magic(state, player_idx, skill_id)),
        SKILL_GOLDYX_FLIGHT => Some(skills_complex::apply_flight(
            state,
            player_idx,
            skill_id,
            undo,
        )),
        SKILL_GOLDYX_UNIVERSAL_POWER => {
            Some(apply_universal_power(state, player_idx, skill_id))
        }
        SKILL_BRAEVALAR_SECRET_WAYS => {
            Some(skills_complex::apply_secret_ways(state, player_idx, skill_id))
        }
        SKILL_KRANG_REGENERATE => Some(skills_complex::apply_regenerate(
            state,
            player_idx,
            skill_id,
            BasicManaColor::Red,
            undo,
        )),
        SKILL_BRAEVALAR_REGENERATE => Some(skills_complex::apply_regenerate(
            state,
            player_idx,
            skill_id,
            BasicManaColor::Green,
            undo,
        )),
        SKILL_WOLFHAWK_DUELING => {
            Some(skills_complex::apply_dueling(state, player_idx, skill_id))
        }
        SKILL_ARYTHEA_INVOCATION => {
            Some(skills_complex::apply_invocation(state, player_idx, skill_id))
        }
        SKILL_ARYTHEA_POLARIZATION => {
            Some(skills_complex::apply_polarization(state, player_idx, skill_id))
        }
        SKILL_KRANG_CURSE => Some(skills_complex::apply_curse(state, player_idx, skill_id)),
        SKILL_BRAEVALAR_FORKED_LIGHTNING => Some(skills_complex::apply_forked_lightning(
            state,
            player_idx,
            skill_id,
        )),
        SKILL_WOLFHAWK_KNOW_YOUR_PREY => Some(skills_complex::apply_know_your_prey(
            state,
            player_idx,
            skill_id,
        )),
        SKILL_KRANG_PUPPET_MASTER => {
            Some(skills_complex::apply_puppet_master(state, player_idx, skill_id))
        }
        SKILL_BRAEVALAR_SHAPESHIFT => {
            Some(skills_complex::apply_shapeshift(state, player_idx, skill_id))
        }
        _ => None,
    }
}


// =============================================================================
// Skill activation
// =============================================================================

/// Whether `player_idx` holds a Turn-scoped borrowed Arythea Invocation charge
/// granted by Circlet of Proficiency (basic).
pub(crate) fn has_borrowed_invocation_charge(state: &GameState, player_idx: usize) -> bool {
    let player_id = &state.players[player_idx].id;
    state.active_modifiers.iter().any(|m| {
        crate::modifiers::modifier_applies_to_player(m, player_id)
            && matches!(
                m.effect,
                mk_types::modifier::ModifierEffect::BorrowedInvocationCharge
            )
    })
}

fn consume_borrowed_invocation_charge(state: &mut GameState, player_idx: usize) -> bool {
    let player_id = &state.players[player_idx].id;
    if let Some(pos) = state.active_modifiers.iter().position(|m| {
        crate::modifiers::modifier_applies_to_player(m, player_id)
            && matches!(
                m.effect,
                mk_types::modifier::ModifierEffect::BorrowedInvocationCharge
            )
    }) {
        state.active_modifiers.remove(pos);
        true
    } else {
        false
    }
}

pub(crate) fn apply_use_skill(
    state: &mut GameState,
    player_idx: usize,
    skill_id: &SkillId,
    undo_stack: &mut UndoStack,
) -> Result<ApplyResult, ApplyError> {
    use mk_data::skills::{get_skill, SkillUsageType};

    let def = get_skill(skill_id.as_str()).ok_or_else(|| {
        ApplyError::InternalError(format!("Unknown skill: {}", skill_id.as_str()))
    })?;

    if !crate::pvp::can_player_activate_skill(state, player_idx, &def) {
        return Err(ApplyError::InternalError(
            "Skill cannot be used in the current PvP combat state".into(),
        ));
    }

    if def.is_motivation {
        let player = &state.players[player_idx];
        if has_motivation_lockout(player) {
            return Err(ApplyError::InternalError(
                "Motivation cannot be used again until the end of your next turn".into(),
            ));
        }
        if player.skill_cooldowns.used_this_round.contains(skill_id) {
            return Err(ApplyError::InternalError(
                "Motivation skill has already been used this round".into(),
            ));
        }
    }

    let effect = def.effect.ok_or_else(|| {
        ApplyError::InternalError(format!("Skill {} has no effect", skill_id.as_str()))
    })?;

    // Reject unavailable custom skills before consuming the cooldown.
    let precomputed_invocation_options = if skill_id.as_str() == SKILL_ARYTHEA_INVOCATION {
        let options = skills_complex::invocation_options(state, player_idx);
        if options.is_empty() {
            return Err(ApplyError::InternalError(
                "Invocation: no immediately spendable mana options".into(),
            ));
        }
        Some(options)
    } else {
        None
    };
    if matches!(
        skill_id.as_str(),
        SKILL_KRANG_REGENERATE | SKILL_BRAEVALAR_REGENERATE
    ) && !is_custom_skill_precondition_met(state, player_idx, skill_id, None)
    {
        return Err(ApplyError::InternalError(
            "Regenerate: requires a wound in hand and spendable mana".into(),
        ));
    }
    if skill_id.as_str() == SKILL_ARYTHEA_POLARIZATION
        && !skills_complex::has_polarization_options(state, player_idx)
    {
        return Err(ApplyError::InternalError(
            "Polarization: no conversion options available".into(),
        ));
    }
    if skill_id.as_str() == SKILL_GOLDYX_FLIGHT
        && !is_custom_skill_precondition_met(state, player_idx, skill_id, None)
    {
        return Err(ApplyError::InternalError(
            "Flight: preconditions not met or no safe destinations".into(),
        ));
    }
    if skill_id.as_str() == SKILL_KRANG_PUPPET_MASTER
        && !is_custom_skill_precondition_met(state, player_idx, skill_id, None)
    {
        return Err(ApplyError::InternalError(
            "Puppet Master: no keepable defeated enemies or usable kept tokens".into(),
        ));
    }
    if def.phase_restriction == mk_data::skills::SkillPhaseRestriction::NotDuringInteraction
        && crate::card_play::is_player_interacting(&state.players[player_idx])
    {
        return Err(ApplyError::InternalError(
            "Skill cannot be used during interaction".into(),
        ));
    }

    // Mark cooldown (or consume a Turn-scoped Circlet borrowed Invocation charge).
    match def.usage_type {
        SkillUsageType::OncePerTurn => {
            if state.players[player_idx]
                .flags
                .contains(PlayerFlags::IS_OUT_OF_TURN_LIMITED_COMBAT)
            {
                return Err(ApplyError::InternalError(
                    "Once-per-turn skills are unavailable in limited combat".into(),
                ));
            }
            if !(skill_id.as_str() == SKILL_ARYTHEA_INVOCATION
                && consume_borrowed_invocation_charge(state, player_idx))
            {
                state.players[player_idx]
                    .skill_cooldowns
                    .used_this_turn
                    .push(skill_id.clone());
            }
        }
        SkillUsageType::OncePerRound if skill_id.as_str() == SKILL_KRANG_SHAMANIC_RITUAL => {
            let flipped = &mut state.players[player_idx].skill_flip_state.flipped_skills;
            if !flipped.contains(skill_id) {
                flipped.push(skill_id.clone());
            }
        }
        SkillUsageType::OncePerRound | SkillUsageType::Interactive => {
            state.players[player_idx]
                .skill_cooldowns
                .used_this_round
                .push(skill_id.clone());
        }
        _ => {}
    }

    // Motivation per-player lockout: block activating or borrowing another Motivation
    // skill for this player until the end of their turn (or next turn if used out of
    // turn, e.g. during PvP DefenderAttendance).
    if def.is_motivation {
        state.players[player_idx]
            .skill_cooldowns
            .active_until_next_turn
            .push(skill_id.clone());
    }

    if let Some(options) = precomputed_invocation_options {
        return skills_complex::apply_invocation_with_options(state, player_idx, skill_id, options);
    }

    // Non-interactive custom skill handlers
    if let Some(result) = dispatch_non_interactive_custom_skill(
        state,
        player_idx,
        skill_id,
        Some(undo_stack),
    ) {
        return result;
    }

    // Interactive / owned-state custom skill handlers
    match skill_id.as_str() {
        SKILL_NOROWAS_PRAYER_OF_WEATHER => {
            return skills_interactive::apply_prayer_of_weather(state, player_idx, skill_id);
        }
        SKILL_ARYTHEA_RITUAL_OF_PAIN => {
            return skills_interactive::apply_ritual_of_pain(state, player_idx, skill_id);
        }
        SKILL_BRAEVALAR_NATURES_VENGEANCE => {
            return skills_interactive::apply_natures_vengeance(state, player_idx, skill_id);
        }
        SKILL_TOVAK_MANA_OVERLOAD => {
            return skills_interactive::apply_mana_overload(state, player_idx, skill_id);
        }
        SKILL_GOLDYX_SOURCE_OPENING => {
            return skills_interactive::apply_source_opening(state, player_idx, skill_id);
        }
        SKILL_WOLFHAWK_WOLFS_HOWL => {
            return skills_interactive::apply_wolfs_howl(state, player_idx, skill_id);
        }
        SKILL_KRANG_MASTER_OF_CHAOS => {
            return skills_interactive::apply_master_of_chaos(
                state,
                player_idx,
                skill_id,
                undo_stack,
            );
        }
        _ => {}
    }

    // Resolve through the shared continuation runner
    effect_queue::continuation::run_effect(
        state,
        player_idx,
        effect_queue::QueuedEffect {
            effect,
            source_card_id: None,
        },
        Vec::new(),
        effect_queue::continuation::PendingChoiceAttribution::skill(skill_id.clone()),
        Some(undo_stack),
    );

    // Note: skills do NOT set HAS_TAKEN_ACTION_THIS_TURN or PLAYED_CARD_FROM_HAND_THIS_TURN

    Ok(ApplyResult {
        needs_reenumeration: true,
        game_ended: false,
        events: Vec::new(),
    })
}

/// Whether `skill_id` can currently be flipped back face-up via `FlipSkillBack`.
pub(crate) fn can_flip_skill_back(
    state: &GameState,
    player_idx: usize,
    skill_id: &SkillId,
) -> bool {
    if state.phase != GamePhase::Round
        || state.game_ended
        || state.round_phase != RoundPhase::PlayerTurns
        || !crate::legal_actions::is_active_player(state, player_idx)
        || crate::legal_actions::immediate_blocking_pending_player_idx(state).is_some()
        || state.pending_cooperative_assault.is_some()
    {
        return false;
    }
    let Some(player) = state.players.get(player_idx) else {
        return false;
    };
    if player.pending.has_active()
        || player
            .flags
            .contains(PlayerFlags::IS_OUT_OF_TURN_LIMITED_COMBAT)
        || !player.skills.contains(skill_id)
        || !player.skill_flip_state.flipped_skills.contains(skill_id)
    {
        return false;
    }
    if crate::legal_actions::utils::must_forfeit_or_announce(state, player)
        || crate::legal_actions::utils::all_wounds_blocks_turn(state, player)
    {
        return false;
    }

    match skill_id.as_str() {
        SKILL_KRANG_SHAMANIC_RITUAL => {
            state.combat.is_none() && state.pvp_combat.is_none()
                && state.pending_cooperative_assault_end_turn.is_none()
                && !player.flags.intersects(
                    PlayerFlags::HAS_TAKEN_ACTION_THIS_TURN
                        | PlayerFlags::IS_RESTING
                        | PlayerFlags::HAS_RESTED_THIS_TURN
                        | PlayerFlags::IS_INTERACTING
                        | PlayerFlags::HAS_COMBATTED_THIS_TURN
                        | PlayerFlags::IS_PEACEFUL_MOMENT_HEALING,
                )
        }
        SKILL_KRANG_ARCANE_DISGUISE => {
            state
                .combat
                .as_ref()
                .is_none_or(|c| c.phase != CombatPhase::AssignDamage)
                && crate::mana::can_afford_mana_cost(state, player_idx, ManaColor::Green)
        }
        _ => false,
    }
}

/// Flip a flipped skill back face-up via its printed trigger (Shamanic Ritual
/// as the turn action, or Arcane Disguise by paying 1 green mana).
pub(crate) fn apply_flip_skill_back(
    state: &mut GameState,
    player_idx: usize,
    skill_id: &SkillId,
) -> Result<ApplyResult, ApplyError> {
    if !can_flip_skill_back(state, player_idx, skill_id) {
        return Err(ApplyError::InternalError(format!(
            "Skill '{}' cannot be flipped back in the current state",
            skill_id.as_str()
        )));
    }

    match skill_id.as_str() {
        SKILL_KRANG_SHAMANIC_RITUAL => {
            let player = &mut state.players[player_idx];
            player
                .skill_flip_state
                .flipped_skills
                .retain(|s| s != skill_id);
            player
                .flags
                .insert(PlayerFlags::HAS_TAKEN_ACTION_THIS_TURN);
        }
        SKILL_KRANG_ARCANE_DISGUISE => {
            let consumed_color =
                crate::mana::consume_mana_cost(state, player_idx, ManaColor::Green).ok_or_else(
                    || {
                        ApplyError::InternalError(
                            "Arcane Disguise flip-back: Green mana is no longer available".into(),
                        )
                    },
                )?;
            crate::card_play::check_mana_enhancement_trigger(state, player_idx, consumed_color);
            state.players[player_idx]
                .skill_flip_state
                .flipped_skills
                .retain(|s| s != skill_id);
        }
        _ => unreachable!("validated by can_flip_skill_back"),
    }

    Ok(ApplyResult {
        needs_reenumeration: true,
        game_ended: false,
        events: Vec::new(),
    })
}

/// Borrow a non-interactive skill via Circlet of Proficiency (basic).
///
/// Dispatches through the skill owner without marking the player's own per-turn
/// or per-round cooldowns or flip state (borrowing a Motivation skill still sets
/// this player's Motivation lockout until end of turn). Once-per-turn (non-flipping)
/// skills execute twice; once-per-round (flipping) skills execute once.
pub(crate) fn apply_borrowed_skill(
    state: &mut GameState,
    player_idx: usize,
    skill_id: &SkillId,
    undo_stack: &mut UndoStack,
) -> Result<ApplyResult, ApplyError> {
    use mk_data::skills::{get_skill, SkillUsageType};
    use mk_types::effect::CardEffect;
    use mk_types::modifier::{ModifierDuration, ModifierEffect, ModifierScope, RuleOverride};
    use mk_types::pending::ChoiceResolution;

    let def = get_skill(skill_id.as_str()).ok_or_else(|| {
        ApplyError::InternalError(format!("Unknown borrowed skill: {}", skill_id.as_str()))
    })?;
    if !matches!(
        def.usage_type,
        SkillUsageType::OncePerTurn | SkillUsageType::OncePerRound
    ) || def.effect.is_none()
    {
        return Err(ApplyError::InternalError(format!(
            "Skill {} cannot be borrowed with Circlet of Proficiency",
            skill_id.as_str()
        )));
    }
    if matches!(def.usage_type, SkillUsageType::OncePerTurn)
        && state.players[player_idx]
            .flags
            .contains(PlayerFlags::IS_OUT_OF_TURN_LIMITED_COMBAT)
    {
        return Err(ApplyError::InternalError(
            "Once-per-turn skills cannot be borrowed in limited combat".into(),
        ));
    }
    if def.is_motivation && has_motivation_lockout(&state.players[player_idx]) {
        return Err(ApplyError::InternalError(
            "Motivation cannot be borrowed while Motivation lockout is active".into(),
        ));
    }

    // Compendium / immediate-spend special cases for Circlet of Proficiency (basic):
    match skill_id.as_str() {
        // WHY: Running two consecutive InvocationDiscard prompts before returning to the
        // turn loop creates 2-token sequential deadlock/ordering traps (e.g. discarding the
        // 1st token's consumer). Run the 1st use now and grant the 2nd as a Turn-scoped
        // BorrowedInvocationCharge so at most one Immediate token exists at any time.
        SKILL_ARYTHEA_INVOCATION => {
            let result = skills_complex::apply_invocation(state, player_idx, skill_id)?;
            push_skill_modifier(
                state,
                player_idx,
                skill_id,
                ModifierDuration::Turn,
                ModifierScope::SelfScope,
                ModifierEffect::BorrowedInvocationCharge,
            );
            return Ok(result);
        }
        // Compendium (Master of Chaos + Circlet): roll a spare mana die, then take
        // the next two clockwise effects in order without mutating owned wheel state.
        SKILL_KRANG_MASTER_OF_CHAOS => {
            let initial_pos =
                skills_interactive::roll_master_of_chaos_initial_position(&mut state.rng);
            undo_stack.set_checkpoint();
            let pos1 = skills_interactive::rotate_clockwise(initial_pos);
            let pos2 = skills_interactive::rotate_clockwise(pos1);
            effect_queue::continuation::run_effects(
                state,
                player_idx,
                vec![
                    effect_queue::QueuedEffect {
                        effect: skills_interactive::master_of_chaos_effect(pos1),
                        source_card_id: None,
                    },
                    effect_queue::QueuedEffect {
                        effect: skills_interactive::master_of_chaos_effect(pos2),
                        source_card_id: None,
                    },
                ],
                effect_queue::continuation::PendingChoiceAttribution::skill(skill_id.clone())
                    .with_resolution(ChoiceResolution::MasterOfChaosGoldChoice),
                Some(undo_stack),
            );
            return Ok(ApplyResult {
                needs_reenumeration: true,
                game_ended: false,
                events: Vec::new(),
            });
        }
        // Battle Frenzy: non-flipping Attack 2 twice (= Attack 4) or flipping Attack 4 once
        // (= Attack 4), without flipping the player's own Battle Frenzy token.
        SKILL_KRANG_BATTLE_FRENZY => {
            effect_queue::continuation::run_effect(
                state,
                player_idx,
                effect_queue::QueuedEffect {
                    effect: CardEffect::GainAttack {
                        amount: 4,
                        combat_type: CombatType::Melee,
                        element: Element::Physical,
                    },
                    source_card_id: None,
                },
                Vec::new(),
                effect_queue::continuation::PendingChoiceAttribution::skill(skill_id.clone()),
                Some(undo_stack),
            );
            return Ok(ApplyResult {
                needs_reenumeration: true,
                game_ended: false,
                events: Vec::new(),
            });
        }
        // Arcane Disguise: non-flipping Influence 2 twice (= Influence 4) OR flipping
        // IgnoreReputation once, without mixing both modes or flipping an owned token.
        SKILL_KRANG_ARCANE_DISGUISE => {
            effect_queue::continuation::run_effect(
                state,
                player_idx,
                effect_queue::QueuedEffect {
                    effect: CardEffect::Choice {
                        options: vec![
                            CardEffect::GainInfluence { amount: 4 },
                            CardEffect::ApplyModifier {
                                effect: ModifierEffect::RuleOverride {
                                    rule: RuleOverride::IgnoreReputation,
                                },
                                duration: ModifierDuration::Turn,
                                scope: ModifierScope::SelfScope,
                            },
                        ],
                    },
                    source_card_id: None,
                },
                Vec::new(),
                effect_queue::continuation::PendingChoiceAttribution::skill(skill_id.clone())
                    .with_resolution(ChoiceResolution::BorrowedSkill),
                Some(undo_stack),
            );
            return Ok(ApplyResult {
                needs_reenumeration: true,
                game_ended: false,
                events: Vec::new(),
            });
        }
        _ => {}
    }

    // Shamanic Ritual is OncePerRound (1 repetition) and flips face-down instead of
    // tracking used_this_round; use BorrowedSkill so borrowing never flips an owned copy.
    let repetitions = match def.usage_type {
        SkillUsageType::OncePerTurn => 2,
        SkillUsageType::OncePerRound => 1,
        SkillUsageType::Passive | SkillUsageType::Interactive => 0,
    };

    let effects: Vec<effect_queue::QueuedEffect> = (0..repetitions)
        .map(|_| effect_queue::QueuedEffect {
            effect: CardEffect::ResolveCircletBasicSkill {
                skill_id: skill_id.clone(),
            },
            source_card_id: None,
        })
        .collect();

    let attribution = if skill_id.as_str() == SKILL_KRANG_SHAMANIC_RITUAL {
        effect_queue::continuation::PendingChoiceAttribution::skill(skill_id.clone())
            .with_resolution(ChoiceResolution::BorrowedSkill)
    } else {
        effect_queue::continuation::PendingChoiceAttribution::skill(skill_id.clone())
    };

    if def.is_motivation {
        state.players[player_idx]
            .skill_cooldowns
            .active_until_next_turn
            .push(skill_id.clone());
    }

    effect_queue::continuation::run_effects(
        state,
        player_idx,
        effects,
        attribution,
        Some(undo_stack),
    );

    Ok(ApplyResult {
        needs_reenumeration: true,
        game_ended: false,
        events: Vec::new(),
    })
}

/// Resolve a single borrowed skill execution step from the effect queue.
pub(crate) fn resolve_borrowed_skill_step(
    state: &mut GameState,
    player_idx: usize,
    skill_id: &SkillId,
    undo: &mut Option<&mut UndoStack>,
) -> BorrowedSkillStep {
    use mk_data::skills::{get_skill, SkillUsageType};

    let Some(def) = get_skill(skill_id.as_str()) else {
        return BorrowedSkillStep::Skipped;
    };
    let Some(effect) = def.effect else {
        return BorrowedSkillStep::Skipped;
    };
    if !matches!(
        def.usage_type,
        SkillUsageType::OncePerTurn | SkillUsageType::OncePerRound
    ) {
        return BorrowedSkillStep::Skipped;
    }

    // Re-check preconditions before each step (the second execution of a once-per-turn
    // skill may have no remaining targets/cards/tokens after the first execution).
    if !is_custom_skill_precondition_met(state, player_idx, skill_id, None) {
        return BorrowedSkillStep::Skipped;
    }

    if let Some(result) = dispatch_non_interactive_custom_skill(
        state,
        player_idx,
        skill_id,
        undo.as_deref_mut(),
    ) {
        return match result {
            Ok(_) => {
                if state.players[player_idx].pending.active.is_some() {
                    BorrowedSkillStep::PendingSet
                } else {
                    BorrowedSkillStep::Applied
                }
            }
            Err(_) => BorrowedSkillStep::Skipped,
        };
    }

    BorrowedSkillStep::Decomposed(effect)
}


// =============================================================================
// Passive + sideways value skill handlers
// =============================================================================

/// Push passive (Permanent) modifiers for a skill when it's acquired.
pub fn push_passive_skill_modifiers(
    state: &mut GameState,
    player_idx: usize,
    skill_id: &SkillId,
) {
    let passives = mk_data::skills::get_passive_modifiers(skill_id.as_str());
    for effect in passives {
        push_skill_modifier(
            state,
            player_idx,
            skill_id,
            mk_types::modifier::ModifierDuration::Permanent,
            mk_types::modifier::ModifierScope::SelfScope,
            effect,
        );
    }
}

/// Remove passive (Permanent) modifiers previously pushed for `skill_id` owned by `player_idx`.
pub fn remove_passive_skill_modifiers(
    state: &mut GameState,
    player_idx: usize,
    skill_id: &SkillId,
) {
    let player_id = &state.players[player_idx].id;
    state.active_modifiers.retain(|m| {
        !(m.duration == mk_types::modifier::ModifierDuration::Permanent
            && matches!(
                &m.source,
                mk_types::modifier::ModifierSource::Skill {
                    skill_id: sid,
                    player_id: pid,
                } if sid == skill_id && pid == player_id
            ))
    });
}


/// Push a modifier with Skill source for the current player.
pub(crate) fn push_skill_modifier(
    state: &mut GameState,
    player_idx: usize,
    skill_id: &SkillId,
    duration: mk_types::modifier::ModifierDuration,
    scope: mk_types::modifier::ModifierScope,
    effect: mk_types::modifier::ModifierEffect,
) {
    let player_id = state.players[player_idx].id.clone();
    crate::modifiers::push_modifier(
        state,
        player_idx,
        "mod",
        mk_types::modifier::ModifierSource::Skill {
            skill_id: skill_id.clone(),
            player_id,
        },
        duration,
        scope,
        effect,
    );
}

/// Push a combat-duration `EnemyStat(Armor)` modifier scoped to `enemy_instance_id`
/// (shared by Curse and Howl of the Pack).
pub(crate) fn push_enemy_armor_modifier(
    state: &mut GameState,
    player_idx: usize,
    skill_id: &SkillId,
    enemy_instance_id: &str,
    amount: i32,
    minimum: u32,
) {
    push_skill_modifier(
        state,
        player_idx,
        skill_id,
        mk_types::modifier::ModifierDuration::Combat,
        mk_types::modifier::ModifierScope::OneEnemy {
            enemy_id: enemy_instance_id.to_string(),
        },
        mk_types::modifier::ModifierEffect::EnemyStat {
            stat: mk_types::modifier::EnemyStat::Armor,
            amount,
            minimum,
            attack_index: None,
            per_resistance: false,
            fortified_amount: None,
            exclude_resistance: None,
        },
    );
}

/// Push a combat-duration `EnemyStat(Attack)` modifier scoped to `enemy_instance_id`
/// (shared by Curse, Nature's Vengeance, and Howl of the Pack).
pub(crate) fn push_enemy_attack_modifier(
    state: &mut GameState,
    player_idx: usize,
    skill_id: &SkillId,
    enemy_instance_id: &str,
    amount: i32,
    attack_index: Option<u32>,
) {
    push_skill_modifier(
        state,
        player_idx,
        skill_id,
        mk_types::modifier::ModifierDuration::Combat,
        mk_types::modifier::ModifierScope::OneEnemy {
            enemy_id: enemy_instance_id.to_string(),
        },
        mk_types::modifier::ModifierEffect::EnemyStat {
            stat: mk_types::modifier::EnemyStat::Attack,
            amount,
            minimum: 0,
            attack_index,
            per_resistance: false,
            fortified_amount: None,
            exclude_resistance: None,
        },
    );
}


/// Allocate the next deterministic per-activation group ID for sideways skill modifiers.
pub(crate) fn next_sideways_activation_group(state: &GameState) -> u32 {
    state
        .active_modifiers
        .iter()
        .filter_map(|m| match &m.effect {
            mk_types::modifier::ModifierEffect::SidewaysValue {
                activation_group, ..
            } => *activation_group,
            _ => None,
        })
        .max()
        .unwrap_or(0)
        + 1
}

/// Push paired Turn/SelfScope wound sideways modifiers (`WoundsPlayableSideways` +
/// `SidewaysValue`) sharing a deterministic activation group.
pub(crate) fn push_wound_sideways_modifiers(
    state: &mut GameState,
    player_idx: usize,
    skill_id: &SkillId,
    new_value: u32,
) {
    use mk_types::modifier::{ModifierDuration, ModifierEffect, ModifierScope, RuleOverride};

    let group = next_sideways_activation_group(state);
    push_skill_modifier(
        state,
        player_idx,
        skill_id,
        ModifierDuration::Turn,
        ModifierScope::SelfScope,
        ModifierEffect::RuleOverride {
            rule: RuleOverride::WoundsPlayableSideways,
        },
    );
    push_skill_modifier(
        state,
        player_idx,
        skill_id,
        ModifierDuration::Turn,
        ModifierScope::SelfScope,
        ModifierEffect::SidewaysValue {
            new_value,
            for_wounds: true,
            condition: None,
            mana_color: None,
            for_card_types: vec![],
            activation_group: Some(group),
        },
    );
}

pub(crate) fn apply_power_of_pain(
    state: &mut GameState,
    player_idx: usize,
    skill_id: &SkillId,
) -> Result<ApplyResult, ApplyError> {
    push_wound_sideways_modifiers(state, player_idx, skill_id, 2);

    Ok(ApplyResult {
        needs_reenumeration: true,
        game_ended: false,
        events: Vec::new(),
    })
}


pub(crate) fn apply_i_dont_give_a_damn(
    state: &mut GameState,
    player_idx: usize,
    skill_id: &SkillId,
) -> Result<ApplyResult, ApplyError> {
    use mk_types::modifier::{ModifierDuration, ModifierEffect, ModifierScope};

    let group = next_sideways_activation_group(state);
    // Base: all non-wound cards sideways value +2
    push_skill_modifier(
        state,
        player_idx,
        skill_id,
        ModifierDuration::Turn,
        ModifierScope::SelfScope,
        ModifierEffect::SidewaysValue {
            new_value: 2,
            for_wounds: false,
            condition: None,
            mana_color: None,
            for_card_types: vec![],
            activation_group: Some(group),
        },
    );
    // Bonus: AA, Spell, Artifact get +3
    push_skill_modifier(
        state,
        player_idx,
        skill_id,
        ModifierDuration::Turn,
        ModifierScope::SelfScope,
        ModifierEffect::SidewaysValue {
            new_value: 3,
            for_wounds: false,
            condition: None,
            mana_color: None,
            for_card_types: vec![
                DeedCardType::AdvancedAction,
                DeedCardType::Spell,
                DeedCardType::Artifact,
            ],
            activation_group: Some(group),
        },
    );

    Ok(ApplyResult {
        needs_reenumeration: true,
        game_ended: false,
        events: Vec::new(),
    })
}


pub(crate) fn apply_who_needs_magic(
    state: &mut GameState,
    player_idx: usize,
    skill_id: &SkillId,
) -> Result<ApplyResult, ApplyError> {
    use mk_types::modifier::{ModifierDuration, ModifierEffect, ModifierScope, RuleOverride, SidewaysCondition};

    let group = next_sideways_activation_group(state);
    // Base: all non-wound cards sideways value +2
    push_skill_modifier(
        state,
        player_idx,
        skill_id,
        ModifierDuration::Turn,
        ModifierScope::SelfScope,
        ModifierEffect::SidewaysValue {
            new_value: 2,
            for_wounds: false,
            condition: None,
            mana_color: None,
            for_card_types: vec![],
            activation_group: Some(group),
        },
    );
    // Bonus: +3 if no mana source die used
    push_skill_modifier(
        state,
        player_idx,
        skill_id,
        ModifierDuration::Turn,
        ModifierScope::SelfScope,
        ModifierEffect::SidewaysValue {
            new_value: 3,
            for_wounds: false,
            condition: Some(SidewaysCondition::NoManaUsed),
            mana_color: None,
            for_card_types: vec![],
            activation_group: Some(group),
        },
    );
    // If no mana used yet, block Source for the rest of turn (persists after sideways consumption)
    if !state.players[player_idx]
        .flags
        .contains(PlayerFlags::USED_MANA_FROM_SOURCE)
    {
        push_skill_modifier(
            state,
            player_idx,
            skill_id,
            ModifierDuration::Turn,
            ModifierScope::SelfScope,
            ModifierEffect::RuleOverride {
                rule: RuleOverride::SourceBlocked,
            },
        );
    }

    Ok(ApplyResult {
        needs_reenumeration: true,
        game_ended: false,
        events: Vec::new(),
    })
}


/// Mana colors Universal Power can add to a sideways card right now: any basic color
/// (tokens, crystals, usable Source dice, Gold standing in when allowed) and Black
/// under night rules. Depleted dice never pay (Universal Power S4).
fn universal_power_colors(state: &GameState, player_idx: usize) -> impl Iterator<Item = ManaColor> + '_ {
    const UNIVERSAL_POWER_COLORS: [ManaColor; 5] = [
        ManaColor::Red,
        ManaColor::Blue,
        ManaColor::Green,
        ManaColor::White,
        ManaColor::Black,
    ];
    UNIVERSAL_POWER_COLORS
        .into_iter()
        .filter(move |&color| crate::mana::can_afford_for_current_mode(state, player_idx, color))
}

pub(crate) fn has_universal_power_mana(state: &GameState, player_idx: usize) -> bool {
    universal_power_colors(state, player_idx).next().is_some()
}

pub(crate) fn apply_universal_power(
    state: &mut GameState,
    player_idx: usize,
    skill_id: &SkillId,
) -> Result<ApplyResult, ApplyError> {
    use mk_types::pending::ChoiceResolution;

    let available_colors: Vec<ManaColor> = universal_power_colors(state, player_idx).collect();
    if available_colors.is_empty() {
        return Err(ApplyError::InternalError(
            "Universal Power: no mana available".into(),
        ));
    }

    if available_colors.len() == 1 {
        // Auto-consume the single option
        let color = available_colors[0];
        let Some(consumed_color) = crate::mana::consume_mana_cost(state, player_idx, color) else {
            return Err(ApplyError::InternalError(
                "Universal Power: mana is no longer available".into(),
            ));
        };
        crate::card_play::check_mana_enhancement_trigger(state, player_idx, consumed_color);
        push_universal_power_modifiers(state, player_idx, skill_id, color);
    } else {
        // Multiple options: set pending choice
        super::set_skill_placeholder_choice(
            state,
            player_idx,
            skill_id,
            available_colors.len(),
            ChoiceResolution::UniversalPowerMana { available_colors },
        );
    }

    Ok(ApplyResult {
        needs_reenumeration: true,
        game_ended: false,
        events: Vec::new(),
    })
}


/// Black mana gives only the base +3, even on a Spell (Universal Power S5).
pub(crate) fn push_universal_power_modifiers(
    state: &mut GameState,
    player_idx: usize,
    skill_id: &SkillId,
    color: ManaColor,
) {
    use mk_types::modifier::{ModifierDuration, ModifierEffect, ModifierScope, SidewaysCondition};

    let group = next_sideways_activation_group(state);
    // Base: all non-wound cards sideways value +3
    push_skill_modifier(
        state,
        player_idx,
        skill_id,
        ModifierDuration::Turn,
        ModifierScope::SelfScope,
        ModifierEffect::SidewaysValue {
            new_value: 3,
            for_wounds: false,
            condition: None,
            mana_color: None,
            for_card_types: vec![],
            activation_group: Some(group),
        },
    );
    let Some(color) = color.to_basic() else {
        return;
    };
    // Bonus: +4 if card color matches spent mana color (BasicAction, AA, Spell)
    push_skill_modifier(
        state,
        player_idx,
        skill_id,
        ModifierDuration::Turn,
        ModifierScope::SelfScope,
        ModifierEffect::SidewaysValue {
            new_value: 4,
            for_wounds: false,
            condition: Some(SidewaysCondition::WithManaMatchingColor),
            mana_color: Some(color),
            for_card_types: vec![
                DeedCardType::BasicAction,
                DeedCardType::AdvancedAction,
                DeedCardType::Spell,
            ],
            activation_group: Some(group),
        },
    );
}

// =============================================================================
// Pub wrappers for testing
// =============================================================================

/// Public wrapper for power_of_pain handler (testing only).
pub fn apply_power_of_pain_pub(state: &mut GameState, player_idx: usize, skill_id: &SkillId) {
    let _ = apply_power_of_pain(state, player_idx, skill_id);
}


