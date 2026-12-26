//! Shades of Tezla Faction Token lifecycle helpers and `#527` ability handlers.
//!
//! Covers single-point eligibility checks, atomic token consumption (play-area
//! removal, same-name per-turn cooldown tracking, faction discard pile placement),
//! free-action interaction discard for `+1` Fame or `+3` Influence, and activation
//! & effect resolution for all 12 one-use Reference Card `377/377` faction tokens.

use mk_data::cards::CARD_WOUND;
use mk_data::faction_tokens::{
    get_faction_token, FactionTokenTiming, AMULET_OF_REAWAKENING, CLOAK_OF_SHIELDING,
    FACTION_TOKEN_INTERACTION_FAME, FACTION_TOKEN_INTERACTION_INFLUENCE, FIRE_GEM, GHOSTLY_ELIXIR,
    HEALING_HERBS, ICE_SHARD, MYSTICAL_MAP, ORB_OF_TWILIGHT, STAFF_OF_CONCEALMENT,
    TOME_OF_RELEARNING, VAMPIRIC_CHALICE, VIAL_OF_TOXIN,
};
use mk_data::pile_helpers::TokenPileStore;
use mk_data::skills::{SKILL_KRANG_MASTER_OF_CHAOS, SKILL_NOROWAS_BONDS_OF_LOYALTY};
use mk_types::effect::CardEffect;
use mk_types::enums::{
    CombatPhase, Element, Faction, FactionTokenDiscardBonus, ManaColor,
};
use mk_types::hex::HexCoord;
use mk_types::ids::{FactionTokenId, SkillId};
use mk_types::modifier::{
    ModifierDuration, ModifierEffect, ModifierScope, ModifierSource, RuleOverride,
};
use mk_types::pending::{ActivePending, ChoiceResolution, PendingChoice};
use mk_types::state::{GameState, PlayerFlags, PlayerState};

use crate::action_result::{ApplyError, ApplyResult};
use crate::undo::UndoStack;

/// Maximum distance (in hexes from player to any hex of the target tile) for *Mystical Map*.
pub(crate) const MYSTICAL_MAP_DISTANCE: u32 = 3;

/// Maximum wounds *Vampiric Chalice* can discard from hand after a single combat.
const VAMPIRIC_CHALICE_MAX_WOUNDS: u32 = 4;

/// *Vial of Toxin* physical attack bonuses by combat type.
const VIAL_OF_TOXIN_MELEE_BONUS: u32 = 3;
const VIAL_OF_TOXIN_RANGED_BONUS: u32 = 2;
const VIAL_OF_TOXIN_SIEGE_BONUS: u32 = 1;

// =============================================================================
// Shared Consumption & Ownership Lookups
// =============================================================================

/// Find a usable (`!acquired_this_turn`) owned copy of `token_id`, enforcing the
/// per-turn same-name limit (`used_faction_tokens_this_turn`).
fn find_usable_faction_token(
    state: &GameState,
    player_idx: usize,
    token_id: &FactionTokenId,
) -> Option<(usize, &'static mk_data::faction_tokens::FactionTokenDef)> {
    let player = state.players.get(player_idx)?;
    if player.used_faction_tokens_this_turn.contains(token_id) {
        return None;
    }
    let def = get_faction_token(token_id.as_str())?;
    let owned_idx = player
        .faction_tokens
        .iter()
        .position(|t| &t.token_id == token_id && !t.acquired_this_turn)?;
    Some((owned_idx, def))
}

/// Remove the consumed copy from play area, record same-name cooldown for this turn,
/// and return the token to its faction discard pile.
fn consume_faction_token(
    state: &mut GameState,
    player_idx: usize,
    owned_idx: usize,
    faction: Faction,
    token_id: &FactionTokenId,
) {
    let player = &mut state.players[player_idx];
    player.faction_tokens.remove(owned_idx);
    player.used_faction_tokens_this_turn.push(token_id.clone());
    state.faction_tokens.discard_token(faction, token_id);
}

/// Push a modifier attributed to `ModifierSource::FactionToken`.
fn push_faction_token_modifier(
    state: &mut GameState,
    player_idx: usize,
    token_id: &FactionTokenId,
    duration: ModifierDuration,
    effect: ModifierEffect,
) {
    let player_id = state.players[player_idx].id.clone();
    crate::modifiers::push_modifier(
        state,
        player_idx,
        "faction_token",
        ModifierSource::FactionToken {
            token_id: token_id.clone(),
            player_id,
        },
        duration,
        ModifierScope::SelfScope,
        effect,
    );
}

// =============================================================================
// Interaction Discard (#526)
// =============================================================================

/// Validate and locate one usable (`!acquired_this_turn`) copy of `token_id`
/// for interaction discard:
///
/// - Player is outside combat, `IS_INTERACTING`, and not resting/rested.
/// - `token_id` is not already in `used_faction_tokens_this_turn`.
/// - `token_id` exists in the faction token registry.
/// - Player owns at least one copy of `token_id` with `!acquired_this_turn`.
fn find_discardable_faction_token(
    state: &GameState,
    player_idx: usize,
    token_id: &FactionTokenId,
) -> Option<(usize, Faction)> {
    if state.combat.is_some() {
        return None;
    }
    let player = state.players.get(player_idx)?;
    if !player.flags.contains(PlayerFlags::IS_INTERACTING)
        || player.flags.contains(PlayerFlags::IS_RESTING)
        || player.flags.contains(PlayerFlags::HAS_RESTED_THIS_TURN)
    {
        return None;
    }
    let (owned_idx, def) = find_usable_faction_token(state, player_idx, token_id)?;
    Some((owned_idx, def.faction))
}

/// Whether `token_id` can be discarded as a free action while interacting for
/// `+1` Fame or `+3` Influence.
pub(crate) fn can_discard_faction_token_for_bonus(
    state: &GameState,
    player_idx: usize,
    token_id: &FactionTokenId,
) -> bool {
    find_discardable_faction_token(state, player_idx, token_id).is_some()
}

/// Execute `LegalAction::DiscardFactionTokenForBonus`.
///
/// Free action while interacting: consumes one usable token copy and grants
/// `+1` Fame or `+3` Influence without setting turn-action or card-play flags.
pub(crate) fn apply_discard_faction_token_for_bonus(
    state: &mut GameState,
    player_idx: usize,
    token_id: &FactionTokenId,
    bonus: FactionTokenDiscardBonus,
) -> Result<ApplyResult, ApplyError> {
    let Some((owned_idx, faction)) = find_discardable_faction_token(state, player_idx, token_id)
    else {
        return Err(ApplyError::InternalError(format!(
            "Faction token '{}' cannot be discarded for bonus in current state",
            token_id.as_str()
        )));
    };

    consume_faction_token(state, player_idx, owned_idx, faction, token_id);
    match bonus {
        FactionTokenDiscardBonus::Fame => {
            crate::fame::award_fame(state, player_idx, FACTION_TOKEN_INTERACTION_FAME);
        }
        FactionTokenDiscardBonus::Influence => {
            state.players[player_idx].influence_points += FACTION_TOKEN_INTERACTION_INFLUENCE;
        }
    }

    Ok(ApplyResult {
        needs_reenumeration: true,
        game_ended: false,
        events: Vec::new(),
    })
}

// =============================================================================
// Token Ability Eligibility & Shared Helpers (#527)
// =============================================================================

fn timing_allows_token(
    state: &GameState,
    player_idx: usize,
    timing: FactionTokenTiming,
) -> bool {
    let player = &state.players[player_idx];
    match timing {
        FactionTokenTiming::NoCombat => state.combat.is_none(),
        FactionTokenTiming::Movement => {
            state.combat.is_none()
                && !player.flags.intersects(
                    PlayerFlags::IS_RESTING
                        | PlayerFlags::HAS_RESTED_THIS_TURN
                        | PlayerFlags::IS_INTERACTING,
                )
        }
        FactionTokenTiming::CombatAction => state.combat.as_ref().is_some_and(|c| {
            matches!(
                c.phase,
                CombatPhase::RangedSiege | CombatPhase::Block | CombatPhase::Attack
            )
        }),
        FactionTokenTiming::CombatAttack => state
            .combat
            .as_ref()
            .is_some_and(|c| matches!(c.phase, CombatPhase::RangedSiege | CombatPhase::Attack)),
        FactionTokenTiming::AnyCombatPhase => state.combat.is_some(),
        FactionTokenTiming::CombatOrPostCombat => {
            state.combat.is_some()
                || (player.flags.contains(PlayerFlags::HAS_COMBATTED_THIS_TURN)
                    && state
                        .completed_combat
                        .as_ref()
                        .is_some_and(|cc| cc.enemies_defeated > 0))
        }
        FactionTokenTiming::AnyTurn => true,
    }
}

/// Distinct Black/Gold colors currently available in the Source for *Orb of Twilight*.
pub(crate) fn orb_of_twilight_colors(state: &GameState) -> Vec<ManaColor> {
    let mut has_black = false;
    let mut has_gold = false;
    for die in &state.source.dice {
        if crate::mana::is_in_source(state, die) {
            match die.color {
                ManaColor::Black => has_black = true,
                ManaColor::Gold
                    if !crate::mana::is_gold_die_reroll_or_reset_blocked(state, die) =>
                {
                    has_gold = true;
                }
                _ => {}
            }
        }
    }
    let mut colors = Vec::new();
    if has_black {
        colors.push(ManaColor::Black);
    }
    if has_gold {
        colors.push(ManaColor::Gold);
    }
    colors
}

/// Flip one available Source die of `source_color` (Black↔Gold) and update depletion.
pub(crate) fn flip_source_die_for_orb(state: &mut GameState, source_color: ManaColor) -> bool {
    let target_color = match source_color {
        ManaColor::Black => ManaColor::Gold,
        ManaColor::Gold => ManaColor::Black,
        _ => return false,
    };
    let Some(die_idx) = state.source.dice.iter().position(|d| {
        crate::mana::is_in_source(state, d)
            && d.color == source_color
            && !crate::mana::is_gold_die_reroll_or_reset_blocked(state, d)
    }) else {
        return false;
    };
    let time_of_day = state.time_of_day;
    let die = &mut state.source.dice[die_idx];
    die.color = target_color;
    die.is_depleted = crate::mana::is_depleted_for_time(target_color, time_of_day);
    true
}

/// Eligible tile slot centers within distance 3 for *Mystical Map*.
pub(crate) fn mystical_map_slots(state: &GameState, player_idx: usize) -> Vec<HexCoord> {
    if crate::card_play::is_rule_active(state, player_idx, RuleOverride::NoExploration) {
        return Vec::new();
    }
    if state.map.tile_deck.countryside.is_empty() && state.map.tile_deck.core.is_empty() {
        return Vec::new();
    }
    let Some(pos) = state.players[player_idx].position else {
        return Vec::new();
    };
    let next_tile_is_core = state.map.tile_deck.countryside.is_empty();
    crate::legal_actions::explore::eligible_explore_slots(
        state,
        pos,
        next_tile_is_core,
        MYSTICAL_MAP_DISTANCE,
    )
}

/// Player skills eligible to be swapped out via *Tome of Relearning*.
///
/// Guards against swapping an interactive skill currently placed in the center
/// and against swapping `Bonds of Loyalty` while a unit is bound to it.
pub(crate) fn tome_of_relearning_eligible_skills(
    state: &GameState,
    player_idx: usize,
) -> Vec<SkillId> {
    let player = &state.players[player_idx];
    player
        .skills
        .iter()
        .filter(|sid| {
            let in_center = state
                .interactive_skill_center
                .iter()
                .any(|p| p.owner_id == player.id && p.skill_id == **sid);
            let is_bound_bonds = sid.as_str() == SKILL_NOROWAS_BONDS_OF_LOYALTY
                && player.bonds_of_loyalty_unit_instance_id.is_some();
            !in_center && !is_bound_bonds
        })
        .cloned()
        .collect()
}

/// Swap `give_skill_id` (owned by `player_idx`) with `take_skill_id` (from `common_skills`).
pub(crate) fn execute_tome_of_relearning_swap(
    state: &mut GameState,
    player_idx: usize,
    give_skill_id: &SkillId,
    take_skill_id: &SkillId,
    undo_stack: Option<&mut UndoStack>,
) {
    // 1. Remove old skill & its permanent passive modifiers.
    crate::skills::activation::remove_passive_skill_modifiers(
        state,
        player_idx,
        give_skill_id,
    );
    {
        let player = &mut state.players[player_idx];
        if let Some(pos) = player.skills.iter().position(|s| s == give_skill_id) {
            player.skills.remove(pos);
        }
        // Clean up cooldown / flip / Master of Chaos state for the swapped-out skill.
        player
            .skill_cooldowns
            .used_this_turn
            .retain(|s| s != give_skill_id);
        player
            .skill_cooldowns
            .used_this_round
            .retain(|s| s != give_skill_id);
        player
            .skill_cooldowns
            .used_this_combat
            .retain(|s| s != give_skill_id);
        player
            .skill_flip_state
            .flipped_skills
            .retain(|s| s != give_skill_id);
        if give_skill_id.as_str() == SKILL_KRANG_MASTER_OF_CHAOS {
            player.master_of_chaos_state = None;
        }
        // Ensure the swapped-in skill arrives refreshed / unused.
        player
            .skill_cooldowns
            .used_this_turn
            .retain(|s| s != take_skill_id);
        player
            .skill_cooldowns
            .used_this_round
            .retain(|s| s != take_skill_id);
        player
            .skill_cooldowns
            .used_this_combat
            .retain(|s| s != take_skill_id);
        player
            .skill_flip_state
            .flipped_skills
            .retain(|s| s != take_skill_id);
    }

    // 2. Exchange in common skills offer.
    if let Some(offer_pos) = state
        .offers
        .common_skills
        .iter()
        .position(|s| s == take_skill_id)
    {
        state.offers.common_skills.remove(offer_pos);
    }
    state.offers.common_skills.push(give_skill_id.clone());

    // 3. Acquire new skill (pushes passive modifiers, inits Master of Chaos / Bonds of Loyalty).
    crate::action_pipeline::on_skill_acquired(
        state,
        player_idx,
        take_skill_id,
        undo_stack,
    );
}

/// Discard up to `min(enemies_defeated, 4)` Wound cards strictly from `player.hand`
/// into `player.discard` (*Vampiric Chalice*). Does NOT count as healing or clear `KNOCKED_OUT`.
pub(crate) fn discard_wounds_from_hand_for_chalice(
    player: &mut PlayerState,
    enemies_defeated: u32,
) -> u32 {
    let max_discard = enemies_defeated.min(VAMPIRIC_CHALICE_MAX_WOUNDS);
    let mut discarded = 0u32;
    player.hand.retain(|c| {
        if discarded < max_discard && c.as_str() == CARD_WOUND {
            discarded += 1;
            false
        } else {
            true
        }
    });
    for _ in 0..discarded {
        player.discard.push(mk_types::ids::CardId::from(CARD_WOUND));
    }
    discarded
}

fn healing_herbs_effect() -> CardEffect {
    CardEffect::Choice {
        options: vec![
            CardEffect::GainHealing { amount: 1 },
            CardEffect::ThrowAwayWoundFromDiscard,
        ],
    }
}

fn is_token_precondition_met(state: &GameState, player_idx: usize, token_id: &str) -> bool {
    match token_id {
        HEALING_HERBS => crate::effect_queue::is_resolvable_excluding_hand_index(
            state,
            player_idx,
            &healing_herbs_effect(),
            None,
        ),
        ORB_OF_TWILIGHT => !orb_of_twilight_colors(state).is_empty(),
        MYSTICAL_MAP => !mystical_map_slots(state, player_idx).is_empty(),
        TOME_OF_RELEARNING => {
            !state.offers.common_skills.is_empty()
                && !tome_of_relearning_eligible_skills(state, player_idx).is_empty()
        }
        // All remaining tokens have no extra precondition beyond their timing gate.
        ICE_SHARD
        | FIRE_GEM
        | CLOAK_OF_SHIELDING
        | VIAL_OF_TOXIN
        | VAMPIRIC_CHALICE
        | GHOSTLY_ELIXIR
        | STAFF_OF_CONCEALMENT
        | AMULET_OF_REAWAKENING => true,
        _ => false,
    }
}

/// Whether `token_id` can currently be activated via `LegalAction::UseFactionToken`.
///
/// Mirrors `apply_use_skill` free-action semantics: usable while `KNOCKED_OUT`
/// (subject to each token's timing & precondition gate).
pub(crate) fn can_use_faction_token(
    state: &GameState,
    player_idx: usize,
    token_id: &FactionTokenId,
) -> bool {
    let Some((_, def)) = find_usable_faction_token(state, player_idx, token_id) else {
        return false;
    };
    if !timing_allows_token(state, player_idx, def.timing) {
        return false;
    }
    is_token_precondition_met(state, player_idx, def.id)
}

/// Execute `LegalAction::UseFactionToken`.
///
/// Free action: never sets `HAS_TAKEN_ACTION_THIS_TURN` or `PLAYED_CARD_FROM_HAND_THIS_TURN`.
pub(crate) fn apply_use_faction_token(
    state: &mut GameState,
    player_idx: usize,
    token_id: &FactionTokenId,
    undo_stack: &mut UndoStack,
) -> Result<ApplyResult, ApplyError> {
    let Some((owned_idx, def)) = find_usable_faction_token(state, player_idx, token_id) else {
        return Err(ApplyError::InternalError(format!(
            "Faction token '{}' is not usable in current state",
            token_id.as_str()
        )));
    };
    if !timing_allows_token(state, player_idx, def.timing)
        || !is_token_precondition_met(state, player_idx, def.id)
    {
        return Err(ApplyError::InternalError(format!(
            "Faction token '{}' cannot be activated in current state",
            token_id.as_str()
        )));
    }

    consume_faction_token(state, player_idx, owned_idx, def.faction, token_id);

    match def.id {
        HEALING_HERBS => {
            crate::effect_queue::continuation::run_effect(
                state,
                player_idx,
                crate::effect_queue::QueuedEffect {
                    effect: healing_herbs_effect(),
                    source_card_id: None,
                },
                Vec::new(),
                crate::effect_queue::continuation::PendingChoiceAttribution::none(),
                Some(undo_stack),
            );
        }
        ICE_SHARD => {
            push_faction_token_modifier(
                state,
                player_idx,
                token_id,
                ModifierDuration::Combat,
                ModifierEffect::SingleCardElement {
                    element: Element::Ice,
                },
            );
        }
        FIRE_GEM => {
            push_faction_token_modifier(
                state,
                player_idx,
                token_id,
                ModifierDuration::Combat,
                ModifierEffect::SingleCardElement {
                    element: Element::Fire,
                },
            );
        }
        CLOAK_OF_SHIELDING => {
            push_faction_token_modifier(
                state,
                player_idx,
                token_id,
                ModifierDuration::Combat,
                ModifierEffect::IgnoreNextWound,
            );
        }
        VIAL_OF_TOXIN => {
            push_faction_token_modifier(
                state,
                player_idx,
                token_id,
                ModifierDuration::Combat,
                ModifierEffect::PhysicalAttackSourceBonus {
                    melee_bonus: VIAL_OF_TOXIN_MELEE_BONUS,
                    ranged_bonus: VIAL_OF_TOXIN_RANGED_BONUS,
                    siege_bonus: VIAL_OF_TOXIN_SIEGE_BONUS,
                },
            );
        }
        GHOSTLY_ELIXIR => {
            push_faction_token_modifier(
                state,
                player_idx,
                token_id,
                ModifierDuration::Combat,
                ModifierEffect::SingleCardRanged,
            );
        }
        VAMPIRIC_CHALICE => {
            if state.combat.is_some() {
                push_faction_token_modifier(
                    state,
                    player_idx,
                    token_id,
                    ModifierDuration::Combat,
                    ModifierEffect::VampiricChalicePending,
                );
            } else if let Some(enemies_defeated) =
                state.completed_combat.as_ref().map(|cc| cc.enemies_defeated)
            {
                discard_wounds_from_hand_for_chalice(&mut state.players[player_idx], enemies_defeated);
            }
        }
        STAFF_OF_CONCEALMENT => {
            crate::effect_queue::continuation::run_effect(
                state,
                player_idx,
                crate::effect_queue::QueuedEffect {
                    effect: CardEffect::GainMove { amount: 2 },
                    source_card_id: None,
                },
                Vec::new(),
                crate::effect_queue::continuation::PendingChoiceAttribution::none(),
                Some(undo_stack),
            );
            // TODO(ambush/pursuit): Ambush provocation and pursuing-enemy immunity
            // deferred until Ambush/Pursuit mechanics are modeled in GameState.
            push_faction_token_modifier(
                state,
                player_idx,
                token_id,
                ModifierDuration::Turn,
                ModifierEffect::RuleOverride {
                    rule: RuleOverride::IgnoreRampagingProvoke,
                },
            );
        }
        AMULET_OF_REAWAKENING => {
            let discard_len = state.players[player_idx].discard.len();
            if discard_len > 1 {
                let idx = state.rng.random_index(discard_len).unwrap_or(0);
                let player = &mut state.players[player_idx];
                let card = player.discard.remove(idx);
                player.put_on_deck_bottom(card);
                undo_stack.set_checkpoint();
            } else if discard_len == 1 {
                let player = &mut state.players[player_idx];
                let card = player.discard.remove(0);
                player.put_on_deck_bottom(card);
            }
            let player = &mut state.players[player_idx];
            player.meditation_hand_limit_bonus =
                player.meditation_hand_limit_bonus.saturating_add(1);
        }
        ORB_OF_TWILIGHT => {
            let colors = orb_of_twilight_colors(state);
            if colors.len() == 1 {
                flip_source_die_for_orb(state, colors[0]);
            } else if colors.len() > 1 {
                let options = vec![CardEffect::Noop; colors.len()];
                state.players[player_idx].pending.active =
                    Some(ActivePending::Choice(PendingChoice {
                        card_id: None,
                        skill_id: None,
                        unit_instance_id: None,
                        options,
                        continuation: Vec::new(),
                        movement_bonus_applied: false,
                        resolution: ChoiceResolution::OrbOfTwilightColor { colors },
                    }));
            }
        }
        MYSTICAL_MAP => {
            let slots = mystical_map_slots(state, player_idx);
            if slots.len() == 1 {
                if let Err(err) = crate::movement::execute_explore_with_params(
                    state,
                    player_idx,
                    slots[0],
                    None,
                    MYSTICAL_MAP_DISTANCE,
                    0,
                ) {
                    return Err(ApplyError::InternalError(format!(
                        "Mystical Map reveal failed: {err:?}"
                    )));
                }
                undo_stack.set_checkpoint();
            } else if slots.len() > 1 {
                let options = vec![CardEffect::Noop; slots.len()];
                state.players[player_idx].pending.active =
                    Some(ActivePending::Choice(PendingChoice {
                        card_id: None,
                        skill_id: None,
                        unit_instance_id: None,
                        options,
                        continuation: Vec::new(),
                        movement_bonus_applied: false,
                        resolution: ChoiceResolution::MysticalMapSlot { slots },
                    }));
            }
        }
        TOME_OF_RELEARNING => {
            let eligible_skill_ids = tome_of_relearning_eligible_skills(state, player_idx);
            let offer_skill_ids = state.offers.common_skills.clone();
            if eligible_skill_ids.len() == 1 && offer_skill_ids.len() == 1 {
                execute_tome_of_relearning_swap(
                    state,
                    player_idx,
                    &eligible_skill_ids[0],
                    &offer_skill_ids[0],
                    Some(undo_stack),
                );
            } else if eligible_skill_ids.len() == 1 {
                let give_skill_id = eligible_skill_ids[0].clone();
                let options = vec![CardEffect::Noop; offer_skill_ids.len()];
                state.players[player_idx].pending.active =
                    Some(ActivePending::Choice(PendingChoice {
                        card_id: None,
                        skill_id: None,
                        unit_instance_id: None,
                        options,
                        continuation: Vec::new(),
                        movement_bonus_applied: false,
                        resolution: ChoiceResolution::TomeOfRelearningTakeSkill {
                            give_skill_id,
                            offer_skill_ids,
                        },
                    }));
            } else {
                let options = vec![CardEffect::Noop; eligible_skill_ids.len()];
                state.players[player_idx].pending.active =
                    Some(ActivePending::Choice(PendingChoice {
                        card_id: None,
                        skill_id: None,
                        unit_instance_id: None,
                        options,
                        continuation: Vec::new(),
                        movement_bonus_applied: false,
                        resolution: ChoiceResolution::TomeOfRelearningGiveSkill {
                            eligible_skill_ids,
                        },
                    }));
            }
        }
        _ => {
            return Err(ApplyError::InternalError(format!(
                "Unknown faction token '{}'",
                def.id
            )));
        }
    }

    Ok(ApplyResult {
        needs_reenumeration: true,
        game_ended: false,
        events: Vec::new(),
    })
}
