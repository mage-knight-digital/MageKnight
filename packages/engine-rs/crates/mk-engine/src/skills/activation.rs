//! Skill application: use_skill dispatcher, sideways skills, and modifier infrastructure.

use mk_types::enums::*;
use mk_types::ids::SkillId;
use mk_types::pending::ActivePending;
use mk_types::state::*;

use crate::effect_queue;
use crate::undo::UndoStack;

use crate::action_result::{ApplyError, ApplyResult};
use super::skills_complex;
use super::skills_interactive;

const ARYTHEA_POWER_OF_PAIN_SKILL_ID: &str = "arythea_power_of_pain";
const ARYTHEA_INVOCATION_SKILL_ID: &str = "arythea_invocation";
const ARYTHEA_POLARIZATION_SKILL_ID: &str = "arythea_polarization";
const ARYTHEA_RITUAL_OF_PAIN_SKILL_ID: &str = "arythea_ritual_of_pain";
const TOVAK_I_DONT_GIVE_A_DAMN_SKILL_ID: &str = "tovak_i_dont_give_a_damn";
const TOVAK_WHO_NEEDS_MAGIC_SKILL_ID: &str = "tovak_who_needs_magic";
const TOVAK_MANA_OVERLOAD_SKILL_ID: &str = "tovak_mana_overload";
const GOLDYX_UNIVERSAL_POWER_SKILL_ID: &str = "goldyx_universal_power";
const GOLDYX_SOURCE_OPENING_SKILL_ID: &str = "goldyx_source_opening";
const NOROWAS_PRAYER_OF_WEATHER_SKILL_ID: &str = "norowas_prayer_of_weather";
const WOLFHAWK_DUELING_SKILL_ID: &str = "wolfhawk_dueling";
const WOLFHAWK_WOLFS_HOWL_SKILL_ID: &str = "wolfhawk_wolfs_howl";
const KRANG_BATTLE_FRENZY_SKILL_ID: &str = "krang_battle_frenzy";
const KRANG_ARCANE_DISGUISE_SKILL_ID: &str = "krang_arcane_disguise";
const KRANG_REGENERATE_SKILL_ID: &str = "krang_regenerate";
const KRANG_PUPPET_MASTER_SKILL_ID: &str = "krang_puppet_master";
const KRANG_MASTER_OF_CHAOS_SKILL_ID: &str = "krang_master_of_chaos";
const KRANG_CURSE_SKILL_ID: &str = "krang_curse";
const BRAEVALAR_FORKED_LIGHTNING_SKILL_ID: &str = "braevalar_forked_lightning";
const BRAEVALAR_SECRET_WAYS_SKILL_ID: &str = "braevalar_secret_ways";
const BRAEVALAR_REGENERATE_SKILL_ID: &str = "braevalar_regenerate";
const BRAEVALAR_NATURES_VENGEANCE_SKILL_ID: &str = "braevalar_natures_vengeance";

/// Skills that modify sideways card values — mutually exclusive.
const SIDEWAYS_SKILLS: &[&str] = &[
    ARYTHEA_POWER_OF_PAIN_SKILL_ID,
    TOVAK_I_DONT_GIVE_A_DAMN_SKILL_ID,
    TOVAK_WHO_NEEDS_MAGIC_SKILL_ID,
    GOLDYX_UNIVERSAL_POWER_SKILL_ID,
    WOLFHAWK_WOLFS_HOWL_SKILL_ID,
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
        GOLDYX_UNIVERSAL_POWER_SKILL_ID => player.pure_mana.iter().any(|t| {
            matches!(
                t.color,
                ManaColor::Red | ManaColor::Blue | ManaColor::Green | ManaColor::White
            )
        }),
        KRANG_REGENERATE_SKILL_ID | BRAEVALAR_REGENERATE_SKILL_ID => {
            let has_wound = player.hand.iter().enumerate().any(|(idx, c)| {
                excluded_hand_index != Some(idx) && c.as_str() == effect_queue::WOUND_CARD_ID
            });
            if !has_wound {
                return false;
            }
            !player.pure_mana.is_empty()
                || player.crystals.red > 0
                || player.crystals.blue > 0
                || player.crystals.green > 0
                || player.crystals.white > 0
                || crate::mana::exact_source_dice(state, player_idx)
                    .next()
                    .is_some()
        }
        WOLFHAWK_DUELING_SKILL_ID => state.combat.as_ref().is_some_and(|combat| {
            combat.enemies.iter().any(|e| {
                crate::combat_resolution::is_eligible_dueling_target(
                    combat,
                    e,
                    &player.id,
                    &state.active_modifiers,
                )
            })
        }),
        ARYTHEA_INVOCATION_SKILL_ID => player
            .hand
            .iter()
            .enumerate()
            .any(|(idx, _)| excluded_hand_index != Some(idx)),
        ARYTHEA_POLARIZATION_SKILL_ID => skills_complex::has_polarization_options(state, player_idx),
        KRANG_CURSE_SKILL_ID => state.combat.as_ref().is_some_and(|combat| {
            let is_ranged_siege = combat.phase == CombatPhase::RangedSiege;
            combat.enemies.iter().any(|e| {
                !e.is_defeated
                    && (!is_ranged_siege
                        || !mk_data::enemies::get_enemy(e.enemy_id.as_str())
                            .map(|d| d.abilities.contains(&EnemyAbilityType::Fortified))
                            .unwrap_or(false))
            })
        }),
        BRAEVALAR_FORKED_LIGHTNING_SKILL_ID => state
            .combat
            .as_ref()
            .is_some_and(|combat| combat.enemies.iter().any(|e| !e.is_defeated)),
        mk_data::skills::WOLFHAWK_KNOW_YOUR_PREY => state.combat.as_ref().is_some_and(|combat| {
            skills_complex::know_your_prey_targets(combat, player.id.as_str())
                .next()
                .is_some()
        }),
        KRANG_PUPPET_MASTER_SKILL_ID => !player.kept_enemy_tokens.is_empty(),
        mk_data::skills::BRAEVALAR_SHAPESHIFT => {
            skills_complex::has_shapeshift_eligible_cards_excluding(
                state,
                player_idx,
                excluded_hand_index,
            )
        }
        BRAEVALAR_NATURES_VENGEANCE_SKILL_ID => state.combat.as_ref().is_some_and(|combat| {
            combat.enemies.iter().any(|e| {
                !e.is_defeated
                    && !e.is_summoner_hidden
                    && mk_data::enemies::get_enemy(e.enemy_id.as_str()).is_some_and(|def| {
                        !crate::combat_resolution::has_ability(def, EnemyAbilityType::Summon)
                            && !crate::combat_resolution::has_ability(
                                def,
                                EnemyAbilityType::SummonGreen,
                            )
                    })
            })
        }),
        _ => true,
    }
}

/// Check phase, motivation cooldown, sideways exclusivity, preconditions, and
/// interaction gating for a skill (ignoring the player's own cooldown/flip state).
pub(crate) fn is_skill_usable_in_context(
    state: &GameState,
    player_idx: usize,
    skill_id: &SkillId,
    def: &mk_data::skills::SkillDefinition,
    excluded_hand_index: Option<usize>,
) -> bool {
    use mk_data::skills::is_motivation_skill;
    use mk_types::modifier::ModifierSource;

    let player = &state.players[player_idx];
    let in_combat = state.combat.is_some();
    let combat_phase = state.combat.as_ref().map(|c| c.phase);

    // Motivation cross-player cooldown
    if def.is_motivation {
        let motivation_used_this_round = state.players.iter().any(|p| {
            p.skill_cooldowns
                .used_this_round
                .iter()
                .any(|id| is_motivation_skill(id.as_str()))
        });
        if motivation_used_this_round {
            return false;
        }
    }

    // Phase restriction check
    if !phase_allows_skill(def.phase_restriction, in_combat, combat_phase) {
        return false;
    }

    // Sideways skills mutual exclusivity: can't activate if another sideways skill
    // already has active modifiers for this player.
    if SIDEWAYS_SKILLS.contains(&skill_id.as_str()) {
        let has_conflict = state.active_modifiers.iter().any(|m| {
            crate::modifiers::modifier_applies_to_player(m, &player.id)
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
    if skill_id.as_str() == KRANG_BATTLE_FRENZY_SKILL_ID {
        let usable_phase = match combat_phase {
            Some(CombatPhase::Attack) => true,
            Some(CombatPhase::RangedSiege) => state.active_modifiers.iter().any(|m| {
                crate::modifiers::modifier_applies_to_player(m, &player.id)
                    && matches!(
                        m.effect,
                        mk_types::modifier::ModifierEffect::AddSiegeToAttacks
                    )
            }),
            _ => false,
        };
        if !usable_phase {
            return false;
        }
    }

    // Suppress influence-only skills when player is not interacting (same as cards).
    // Arcane Disguise is exempt because its IgnoreReputation option is usable outside
    // interaction (pending-choice enumeration hides its Influence option when not interacting).
    let is_interacting = (player.flags.contains(PlayerFlags::IS_INTERACTING)
        && !player.flags.contains(PlayerFlags::IS_RESTING)
        && !player.flags.contains(PlayerFlags::HAS_RESTED_THIS_TURN))
        || player.flags.contains(PlayerFlags::IS_PEACEFUL_MOMENT_HEALING);
    if !is_interacting && skill_id.as_str() != KRANG_ARCANE_DISGUISE_SKILL_ID {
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

    // Shapeshift currently only writes ModifierEffect::ShapeshiftActive, which card
    // enumeration and execution do not consume yet; exclude it from Circlet until wired up.
    if skill_id.as_str() == mk_data::skills::BRAEVALAR_SHAPESHIFT {
        return false;
    }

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
        ARYTHEA_POWER_OF_PAIN_SKILL_ID => Some(apply_power_of_pain(state, player_idx, skill_id)),
        TOVAK_I_DONT_GIVE_A_DAMN_SKILL_ID => {
            Some(apply_i_dont_give_a_damn(state, player_idx, skill_id))
        }
        TOVAK_WHO_NEEDS_MAGIC_SKILL_ID => Some(apply_who_needs_magic(state, player_idx, skill_id)),
        GOLDYX_UNIVERSAL_POWER_SKILL_ID => {
            Some(apply_universal_power(state, player_idx, skill_id))
        }
        BRAEVALAR_SECRET_WAYS_SKILL_ID => {
            Some(skills_complex::apply_secret_ways(state, player_idx, skill_id))
        }
        KRANG_REGENERATE_SKILL_ID => Some(skills_complex::apply_regenerate(
            state,
            player_idx,
            skill_id,
            BasicManaColor::Red,
            undo,
        )),
        BRAEVALAR_REGENERATE_SKILL_ID => Some(skills_complex::apply_regenerate(
            state,
            player_idx,
            skill_id,
            BasicManaColor::Green,
            undo,
        )),
        WOLFHAWK_DUELING_SKILL_ID => {
            Some(skills_complex::apply_dueling(state, player_idx, skill_id))
        }
        ARYTHEA_INVOCATION_SKILL_ID => {
            Some(skills_complex::apply_invocation(state, player_idx, skill_id))
        }
        ARYTHEA_POLARIZATION_SKILL_ID => {
            Some(skills_complex::apply_polarization(state, player_idx, skill_id))
        }
        KRANG_CURSE_SKILL_ID => Some(skills_complex::apply_curse(state, player_idx, skill_id)),
        BRAEVALAR_FORKED_LIGHTNING_SKILL_ID => Some(skills_complex::apply_forked_lightning(
            state,
            player_idx,
            skill_id,
        )),
        mk_data::skills::WOLFHAWK_KNOW_YOUR_PREY => Some(skills_complex::apply_know_your_prey(
            state,
            player_idx,
            skill_id,
        )),
        WOLFHAWK_WOLFS_HOWL_SKILL_ID => Some(apply_wolfs_howl(state, player_idx, skill_id)),
        KRANG_PUPPET_MASTER_SKILL_ID => {
            Some(skills_complex::apply_puppet_master(state, player_idx, skill_id))
        }
        mk_data::skills::BRAEVALAR_SHAPESHIFT => {
            Some(skills_complex::apply_shapeshift(state, player_idx, skill_id))
        }
        _ => None,
    }
}


// =============================================================================
// Skill activation
// =============================================================================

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

    let effect = def.effect.ok_or_else(|| {
        ApplyError::InternalError(format!("Skill {} has no effect", skill_id.as_str()))
    })?;

    // Reject an unavailable conversion before consuming the once-per-turn use.
    if skill_id.as_str() == ARYTHEA_POLARIZATION_SKILL_ID
        && !skills_complex::has_polarization_options(state, player_idx)
    {
        return Err(ApplyError::InternalError(
            "Polarization: no conversion options available".into(),
        ));
    }

    // Mark cooldown
    let player = &mut state.players[player_idx];
    match def.usage_type {
        SkillUsageType::OncePerTurn => {
            player
                .skill_cooldowns
                .used_this_turn
                .push(skill_id.clone());
        }
        SkillUsageType::OncePerRound | SkillUsageType::Interactive => {
            player
                .skill_cooldowns
                .used_this_round
                .push(skill_id.clone());
        }
        _ => {}
    }

    // Motivation cross-hero cooldown: mark all motivation skill IDs as used this round
    // so no other player (or this player) can use any motivation until round end.
    if def.is_motivation {
        // The skill itself is already marked above. The cross-player check happens
        // in enumeration by scanning all players' used_this_round for motivation skills.
        // No extra action needed here.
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
        NOROWAS_PRAYER_OF_WEATHER_SKILL_ID => {
            return skills_interactive::apply_prayer_of_weather(state, player_idx, skill_id);
        }
        ARYTHEA_RITUAL_OF_PAIN_SKILL_ID => {
            return skills_interactive::apply_ritual_of_pain(state, player_idx, skill_id);
        }
        BRAEVALAR_NATURES_VENGEANCE_SKILL_ID => {
            return skills_interactive::apply_natures_vengeance(state, player_idx, skill_id);
        }
        TOVAK_MANA_OVERLOAD_SKILL_ID => {
            return skills_interactive::apply_mana_overload(state, player_idx, skill_id);
        }
        GOLDYX_SOURCE_OPENING_SKILL_ID => {
            return skills_interactive::apply_source_opening(state, player_idx, skill_id);
        }
        KRANG_MASTER_OF_CHAOS_SKILL_ID => {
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

/// Borrow a non-interactive skill via Circlet of Proficiency (basic).
///
/// Dispatches through the skill owner without marking the player's own cooldowns
/// or flip state. Once-per-turn (non-flipping) skills execute twice; once-per-round
/// (flipping) skills execute once.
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

    // Compendium special cases for Krang's flip-capable and wheel skills:
    match skill_id.as_str() {
        // Compendium (Master of Chaos + Circlet): roll a spare mana die, then take
        // the next two clockwise effects in order without mutating owned wheel state.
        KRANG_MASTER_OF_CHAOS_SKILL_ID => {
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
        KRANG_BATTLE_FRENZY_SKILL_ID => {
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
        KRANG_ARCANE_DISGUISE_SKILL_ID => {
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
                effect_queue::continuation::PendingChoiceAttribution::skill(skill_id.clone()),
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

    effect_queue::continuation::run_effects(
        state,
        player_idx,
        effects,
        effect_queue::continuation::PendingChoiceAttribution::skill(skill_id.clone()),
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


pub(crate) fn apply_power_of_pain(
    state: &mut GameState,
    player_idx: usize,
    skill_id: &SkillId,
) -> Result<ApplyResult, ApplyError> {
    use mk_types::modifier::{ModifierDuration, ModifierEffect, ModifierScope, RuleOverride};

    // Push RuleOverride: WoundsPlayableSideways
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
    // Push SidewaysValue: wounds get value 2
    push_skill_modifier(
        state,
        player_idx,
        skill_id,
        ModifierDuration::Turn,
        ModifierScope::SelfScope,
        ModifierEffect::SidewaysValue {
            new_value: 2,
            for_wounds: true,
            condition: None,
            mana_color: None,
            for_card_types: vec![],
        },
    );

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
        },
    );
    // If no mana used yet, block Source for the rest of turn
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


pub(crate) fn apply_universal_power(
    state: &mut GameState,
    player_idx: usize,
    skill_id: &SkillId,
) -> Result<ApplyResult, ApplyError> {
    use mk_types::effect::CardEffect;
    use mk_types::pending::{ChoiceResolution, PendingChoice};

    // Collect available basic mana colors from tokens
    let player = &state.players[player_idx];
    let mut available_colors: Vec<BasicManaColor> = Vec::new();
    let mut seen = [false; 4];
    for token in &player.pure_mana {
        let idx = match token.color {
            ManaColor::Red => Some(0),
            ManaColor::Blue => Some(1),
            ManaColor::Green => Some(2),
            ManaColor::White => Some(3),
            _ => None,
        };
        if let Some(i) = idx {
            if !seen[i] {
                seen[i] = true;
                available_colors.push(match i {
                    0 => BasicManaColor::Red,
                    1 => BasicManaColor::Blue,
                    2 => BasicManaColor::Green,
                    _ => BasicManaColor::White,
                });
            }
        }
    }

    if available_colors.is_empty() {
        return Err(ApplyError::InternalError(
            "Universal Power: no basic mana tokens available".into(),
        ));
    }

    if available_colors.len() == 1 {
        // Auto-consume the single option
        let color = available_colors[0];
        let mana_color = ManaColor::from(color);
        let player = &mut state.players[player_idx];
        if let Some(pos) = player.pure_mana.iter().position(|t| t.color == mana_color) {
            player.pure_mana.remove(pos);
        }
        push_universal_power_modifiers(state, player_idx, skill_id, color);
    } else {
        // Multiple options: set pending choice
        let options: Vec<CardEffect> = available_colors
            .iter()
            .map(|_| CardEffect::Noop)
            .collect();
        state.players[player_idx].pending.active =
            Some(ActivePending::Choice(PendingChoice {
                card_id: None,
                skill_id: Some(skill_id.clone()),
                unit_instance_id: None,
                options,
                continuation: vec![],
                movement_bonus_applied: false,
                resolution: ChoiceResolution::UniversalPowerMana {
                    available_colors,
                },
            }));
    }

    Ok(ApplyResult {
        needs_reenumeration: true,
        game_ended: false,
        events: Vec::new(),
    })
}


pub(crate) fn push_universal_power_modifiers(
    state: &mut GameState,
    player_idx: usize,
    skill_id: &SkillId,
    color: BasicManaColor,
) {
    use mk_types::modifier::{ModifierDuration, ModifierEffect, ModifierScope, SidewaysCondition};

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
        },
    );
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
        },
    );
}


pub(crate) fn apply_wolfs_howl(
    state: &mut GameState,
    player_idx: usize,
    skill_id: &SkillId,
) -> Result<ApplyResult, ApplyError> {
    use mk_types::modifier::{ModifierDuration, ModifierEffect, ModifierScope};

    let player = &state.players[player_idx];
    let level_stats = mk_data::levels::get_level_stats(player.level);
    let units_count = player.units.len() as u32;
    let empty_slots = level_stats.command_slots.saturating_sub(units_count);
    let value = 4 + empty_slots;

    push_skill_modifier(
        state,
        player_idx,
        skill_id,
        ModifierDuration::Turn,
        ModifierScope::SelfScope,
        ModifierEffect::SidewaysValue {
            new_value: value,
            for_wounds: false,
            condition: None,
            mana_color: None,
            for_card_types: vec![],
        },
    );

    Ok(ApplyResult {
        needs_reenumeration: true,
        game_ended: false,
        events: Vec::new(),
    })
}


// =============================================================================
// Pub wrappers for testing
// =============================================================================

/// Public wrapper for power_of_pain handler (testing only).
pub fn apply_power_of_pain_pub(state: &mut GameState, player_idx: usize, skill_id: &SkillId) {
    let _ = apply_power_of_pain(state, player_idx, skill_id);
}


