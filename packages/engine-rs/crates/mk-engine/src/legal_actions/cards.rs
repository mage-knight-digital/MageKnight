use arrayvec::ArrayVec;
use mk_data::cards::{
    get_card, CardCategory, CardDefinition, PoweredBy, CARD_SPACE_BENDING, CARD_WOUND,
};
use mk_types::effect::CardEffect;
use mk_types::enums::*;
use mk_types::ids::CardId;
use mk_types::legal_action::LegalAction;
use mk_types::modifier::{ModifierEffect, ModifierScope, RuleOverride};
use mk_types::pending::{CardManaPayment, EffectMode, SelectEnemyTemplate};
use mk_types::state::{GameState, PlayerFlags};

use crate::card_payment::can_pay_from_hand;
use crate::card_play::{get_effective_sideways_value_for_powered_by, is_rule_active};
use crate::combat_resolution;
use crate::effect_queue::{
    payment_preserves_effect_resources,
};

/// True if every category for this effect is Combat (i.e., the card has no non-combat utility).
fn is_combat_only(categories: &[CardCategory]) -> bool {
    !categories.is_empty() && categories.iter().all(|c| *c == CardCategory::Combat)
}

fn has_player_modifier(
    state: &GameState,
    player_idx: usize,
    predicate: impl Fn(&ModifierEffect) -> bool,
) -> bool {
    let player_id = &state.players[player_idx].id;
    crate::modifiers::modifiers_for(
        &state.active_modifiers,
        crate::modifiers::ModifierTarget::Player(player_id),
    )
    .any(|m| predicate(&m.effect))
}

/// Check if the player has an active attack conversion modifier
/// (TransformAttacksColdFire or AddSiegeToAttacks) that makes sideways melee
/// attacks useful in RangedSiege phase.
fn has_attack_conversion_modifier(state: &GameState, player_idx: usize) -> bool {
    has_player_modifier(state, player_idx, |effect| {
        matches!(
            effect,
            ModifierEffect::TransformAttacksColdFire | ModifierEffect::AddSiegeToAttacks
        )
    })
}

/// Check if the player has an active `SingleCardRanged` modifier (*Ghostly Elixir*).
fn has_single_card_ranged_modifier(state: &GameState, player_idx: usize) -> bool {
    has_player_modifier(state, player_idx, |effect| {
        matches!(effect, ModifierEffect::SingleCardRanged)
    })
}

/// Whether `card_id` is a standalone Action card eligible for *Ghostly Elixir* in `RangedSiege`.
fn is_ghostly_elixir_card(card_def: &CardDefinition, card_id: &CardId) -> bool {
    matches!(
        card_def.card_type,
        DeedCardType::BasicAction | DeedCardType::AdvancedAction
    ) && card_id.as_str() != mk_data::cards::CARD_CONCENTRATION
        && card_id.as_str() != mk_data::cards::CARD_GOLDYX_WILL_FOCUS
        && card_id.as_str() != mk_data::cards::CARD_MAXIMAL_EFFECT
}

/// Check if the combat has any undefeated cumbersome enemy (native or modifier-granted).
fn has_cumbersome_enemy(state: &GameState, player_idx: usize) -> bool {
    state.combat.as_ref().is_some_and(|combat| {
        combat_resolution::has_cumbersome_enemy_in_combat(
            combat,
            &state.active_modifiers,
            &state.players[player_idx].id,
        )
    })
}

const NON_ARCANE_IMMUNE_TEMPLATE: SelectEnemyTemplate = SelectEnemyTemplate {
    exclude_arcane_immune: true,
    ..SelectEnemyTemplate::new()
};

/// State-dependent flags governing normal-turn card enumeration and pruning.
#[derive(Debug, Clone, Copy)]
struct NormalPlayabilityContext {
    is_resting: bool,
    has_rested: bool,
    is_interacting: bool,
    can_use_influence_for_explore: bool,
    has_learning_discount: bool,
    min_spent_allowed_unit_level: Option<u8>,
    has_taken_action: bool,
    has_combatted: bool,
    pursuit_resolved: bool,
    in_maze_entry: bool,
    in_coop_pre_move: bool,
}

impl NormalPlayabilityContext {
    fn from_state(state: &GameState, player_idx: usize) -> Self {
        let player = &state.players[player_idx];
        let is_resting = player.flags.contains(PlayerFlags::IS_RESTING);
        let has_rested = player.flags.contains(PlayerFlags::HAS_RESTED_THIS_TURN);
        let is_interacting = crate::card_play::is_player_interacting(player);
        let in_maze_entry = player.maze_entry.is_some();
        let in_coop_pre_move =
            crate::cooperative_assault::is_in_cooperative_pre_move(state, player_idx)
                || crate::volkare_coop::is_in_pre_move(state, player_idx);
        Self {
            is_resting,
            has_rested,
            is_interacting,
            can_use_influence_for_explore: crate::faction_scenarios::can_use_influence_for_explore(
                state,
                player_idx,
            ),
            has_learning_discount: !in_maze_entry
                && crate::commerce::has_active_learning_discount(state, player_idx),
            min_spent_allowed_unit_level: crate::unit_eligibility::min_spent_allowed_unit_level(
                state, player_idx,
            ),
            has_taken_action: player.flags.contains(PlayerFlags::HAS_TAKEN_ACTION_THIS_TURN),
            has_combatted: player.flags.contains(PlayerFlags::HAS_COMBATTED_THIS_TURN),
            pursuit_resolved: player
                .flags
                .contains(PlayerFlags::PURSUIT_RESOLVED_THIS_TURN),
            in_maze_entry,
            in_coop_pre_move,
        }
    }

    fn is_effect_dominated(
        &self,
        effect: &CardEffect,
        categories: &[CardCategory],
        transformed: bool,
    ) -> bool {
        let combat_only = if transformed {
            is_effect_combat_only(effect)
        } else {
            is_combat_only(categories)
        };
        let influence_useless = !self.is_interacting
            && !self.can_use_influence_for_explore
            && !self.has_learning_discount;
        (influence_useless
            && (is_influence_only(effect)
                || ready_units_for_influence_max_level(effect).is_some_and(|max_level| {
                    self.min_spent_allowed_unit_level
                        .is_none_or(|lvl| lvl > max_level)
                })))
            || (!(self.in_maze_entry || self.in_coop_pre_move)
                && (self.is_interacting
                    || self.is_resting
                    || self.has_rested
                    || self.has_taken_action
                    || self.pursuit_resolved)
                && is_move_only(effect))
            || combat_only
    }

    /// Normal sideways rules:
    /// - While resting or after rest: no sideways plays.
    /// - While interacting (or Peaceful Moment healing window): Influence only.
    /// - Otherwise: Move (unless after combat or Pursuit movement end outside Maze or cooperative
    ///   Pre-Move entry) plus Influence when an active `LearningDiscount` modifier is present
    ///   outside Maze entry.
    fn allowed_sideways(&self) -> ArrayVec<SidewaysAs, 2> {
        let mut allowed = ArrayVec::new();
        if self.is_resting || self.has_rested {
            return allowed;
        }
        if self.is_interacting {
            allowed.push(SidewaysAs::Influence);
            return allowed;
        }
        if !(self.has_combatted
            || (self.pursuit_resolved && !(self.in_maze_entry || self.in_coop_pre_move)))
        {
            allowed.push(SidewaysAs::Move);
        }
        if self.has_learning_discount {
            allowed.push(SidewaysAs::Influence);
        }
        allowed
    }
}

/// State-dependent combat rules governing card and pending-choice pruning.
#[derive(Debug, Clone, Copy)]
pub(crate) struct CombatPlayabilityContext {
    phase: CombatPhase,
    is_pvp: bool,
    allow_sideways: bool,
    siege_only: bool,
    pve_ranged_blocked: bool,
    has_siege_add: bool,
    has_ranged_to_siege: bool,
    has_attack_conversion: bool,
    has_single_card_ranged: bool,
    allow_single_card_ranged: bool,
    has_cumbersome_enemy: bool,
    has_ranged_hittable_enemy: bool,
    has_non_arcane_immune_enemy: bool,
    move_cards_in_combat: bool,
    influence_cards_in_combat: bool,
}

impl CombatPlayabilityContext {
    pub(crate) fn from_state(
        state: &GameState,
        player_idx: usize,
        phase: CombatPhase,
    ) -> Self {
        let in_ranged_siege = phase == CombatPhase::RangedSiege;
        let in_block = phase == CombatPhase::Block;
        let has_siege_add =
            in_ranged_siege && crate::combat::has_add_siege_to_attacks(state, player_idx);
        let has_ranged_to_siege =
            in_ranged_siege && crate::combat::has_ranged_to_siege_modifier(state, player_idx);
        let pvp_fortified_attack = in_ranged_siege
            && state.pvp_combat.as_deref().is_some_and(|pvp| {
                pvp.sub_phase == mk_types::enums::PvpSubPhase::Attack
                    && crate::pvp::is_pvp_fortified_for_player(state, pvp, player_idx)
            });
        let combat = state.combat.as_deref();
        let pve_ranged_blocked = in_ranged_siege
            && combat.is_some_and(|c| {
                super::units::attack_type_blocked_in_rangedsiege(
                    state,
                    player_idx,
                    c,
                    CombatType::Ranged,
                )
            });
        let has_ranged_hittable_enemy = in_ranged_siege
            && (combat.is_some_and(|c| {
                let attack_type = if has_ranged_to_siege {
                    CombatType::Siege
                } else {
                    CombatType::Ranged
                };
                !super::combat::eligible_attack_targets(
                    c,
                    attack_type,
                    &state.active_modifiers,
                    Some(state.players[player_idx].id.as_str()),
                )
                .is_empty()
            }) || (state.pvp_combat.is_some()
                && (!pvp_fortified_attack || has_ranged_to_siege)));
        let has_non_arcane_immune_enemy = matches!(
            phase,
            CombatPhase::RangedSiege | CombatPhase::Block | CombatPhase::Attack
        ) && (combat.is_some_and(|c| {
            crate::select_enemy::select_enemy_has_target(
                state,
                player_idx,
                c,
                &NON_ARCANE_IMMUNE_TEMPLATE,
            )
        }) || state.pvp_combat.as_deref().is_some_and(|pvp| {
            crate::pvp::is_pvp_fortified_for_player(state, pvp, player_idx)
                || crate::pvp::pvp_has_any_unwounded_opponent_unit(state, pvp, player_idx)
        }));
        Self {
            phase,
            is_pvp: state.pvp_combat.is_some(),
            allow_sideways: !crate::pvp::is_pvp_sideways_blocked(state),
            siege_only: pvp_fortified_attack,
            pve_ranged_blocked,
            has_siege_add,
            has_ranged_to_siege,
            has_attack_conversion: in_ranged_siege
                && if state.pvp_combat.is_some() {
                    // Bare TransformAttacksColdFire leaves Melee attacks in `normal_elements`,
                    // which PvP RangedSiege ignores; only AddSiegeToAttacks makes them eligible.
                    has_siege_add
                } else {
                    has_attack_conversion_modifier(state, player_idx)
                },
            has_single_card_ranged: in_ranged_siege
                && has_single_card_ranged_modifier(state, player_idx),
            allow_single_card_ranged: false,
            has_cumbersome_enemy: in_block && has_cumbersome_enemy(state, player_idx),
            has_ranged_hittable_enemy,
            has_non_arcane_immune_enemy,
            move_cards_in_combat: (in_ranged_siege || in_block)
                && is_rule_active(state, player_idx, RuleOverride::MoveCardsInCombat),
            influence_cards_in_combat: (in_ranged_siege || in_block)
                && is_rule_active(state, player_idx, RuleOverride::InfluenceCardsInCombat),
        }
    }

    fn is_card_effect_dominated(&self, effect: &CardEffect, categories: &[CardCategory]) -> bool {
        // Healing and non-combat artifact effects cannot be played face-up in any combat phase,
        // except Choice cards carrying CardCategory::Combat (e.g. One With The Land), whose
        // GainHealing option is filtered out during choice resolution.
        let forbidden = if matches!(effect, CardEffect::Choice { .. })
            && categories.contains(&CardCategory::Combat)
        {
            contains_primary_leaf(effect, is_non_combat_unit_leaf)
        } else {
            contains_combat_forbidden_effect(effect)
        };
        let attack_phase_only_blocked = self.phase != CombatPhase::Attack
            && contains_attack_phase_only_effect(effect);
        forbidden || attack_phase_only_blocked || is_dominated_in_combat(self, effect)
    }

    /// Combat sideways rules:
    /// - Attack phase: Attack.
    /// - RangedSiege phase: Attack only when modifiers convert melee → ColdFire or Siege.
    /// - Block phase: Block.
    /// - AssignDamage phase: none.
    fn allowed_sideways(&self) -> ArrayVec<SidewaysAs, 2> {
        let mut allowed = ArrayVec::new();
        if !self.allow_sideways {
            return allowed;
        }
        match self.phase {
            CombatPhase::Attack => allowed.push(SidewaysAs::Attack),
            CombatPhase::RangedSiege if self.has_attack_conversion => {
                allowed.push(SidewaysAs::Attack)
            }
            CombatPhase::Block => allowed.push(SidewaysAs::Block),
            CombatPhase::RangedSiege | CombatPhase::AssignDamage => {}
        }
        allowed
    }
}

#[derive(Debug, Clone, Copy)]
enum CardEnumerationMode {
    Normal(NormalPlayabilityContext),
    Combat(CombatPlayabilityContext),
}

impl CardEnumerationMode {
    fn combat_ctx(&self) -> Option<&CombatPlayabilityContext> {
        match self {
            Self::Normal(_) => None,
            Self::Combat(ctx) => Some(ctx),
        }
    }

    fn for_card(self, card_def: &CardDefinition, card_id: &CardId) -> Self {
        match self {
            Self::Normal(ctx) => Self::Normal(ctx),
            Self::Combat(mut ctx) => {
                ctx.allow_single_card_ranged =
                    ctx.has_single_card_ranged && is_ghostly_elixir_card(card_def, card_id);
                Self::Combat(ctx)
            }
        }
    }

    fn is_effect_dominated(
        &self,
        effect: &CardEffect,
        categories: &[CardCategory],
        transformed: bool,
    ) -> bool {
        match self {
            Self::Normal(ctx) => ctx.is_effect_dominated(effect, categories, transformed),
            Self::Combat(ctx) => ctx.is_card_effect_dominated(effect, categories),
        }
    }

    fn allowed_sideways(&self) -> ArrayVec<SidewaysAs, 2> {
        match self {
            Self::Normal(ctx) => ctx.allowed_sideways(),
            Self::Combat(ctx) => ctx.allowed_sideways(),
        }
    }
}

pub(super) fn enumerate_normal_cards(
    state: &GameState,
    player_idx: usize,
    actions: &mut Vec<LegalAction>,
) {
    let mode = CardEnumerationMode::Normal(NormalPlayabilityContext::from_state(state, player_idx));
    enumerate_hand_cards(state, player_idx, mode, actions);
}

pub(super) fn enumerate_combat_cards(
    state: &GameState,
    player_idx: usize,
    combat_phase: CombatPhase,
    actions: &mut Vec<LegalAction>,
) {
    let mode = CardEnumerationMode::Combat(CombatPlayabilityContext::from_state(
        state,
        player_idx,
        combat_phase,
    ));
    enumerate_hand_cards(state, player_idx, mode, actions);
}

struct HandCardEntry<'a> {
    hand_index: usize,
    card_id: &'a CardId,
    card_def: &'a CardDefinition,
}

fn enumerate_hand_cards(
    state: &GameState,
    player_idx: usize,
    mode: CardEnumerationMode,
    actions: &mut Vec<LegalAction>,
) {
    let player = &state.players[player_idx];
    let allowed_sideways = mode.allowed_sideways();

    // Collect basic, powered, and sideways separately to emit in category order.
    let mut basic_actions = Vec::new();
    let mut powered_actions = Vec::new();
    let mut sideways_actions = Vec::new();

    for (hand_index, card_id) in player.hand.iter().enumerate() {
        let Some(card_def) = get_card(card_id.as_str()) else {
            continue;
        };

        let is_wound = card_id.as_str() == CARD_WOUND;

        // Wounds have no basic/powered effect — skip to sideways.
        if !is_wound {
            let entry = HandCardEntry {
                hand_index,
                card_id,
                card_def: &card_def,
            };

            let basic_effect = crate::skills::skills_complex::apply_shapeshift_for_card(
                state,
                player_idx,
                card_id.as_str(),
                &card_def.basic_effect,
            );

            let card_mode = mode.for_card(&card_def, card_id);

            // Category 2: PlayCardBasic — allowed during rest (FAQ S3), suppressed when basic effect is Noop (e.g. unit-assigned banners).
            if !matches!(&*basic_effect, CardEffect::Noop)
                && !card_mode.is_effect_dominated(
                &basic_effect,
                card_def.basic_categories,
                matches!(basic_effect, std::borrow::Cow::Owned(_)),
            )
                && can_pay_from_hand(
                state,
                player_idx,
                &card_def,
                EffectMode::Basic,
                None,
                Some(hand_index),
            ) && is_effect_playable_with_ctx(
                state,
                player_idx,
                hand_index,
                &basic_effect,
                card_mode.combat_ctx(),
                Some(card_id.as_str()),
            ) {
                basic_actions.push(LegalAction::PlayCardBasic {
                    hand_index,
                    card_id: card_id.clone(),
                });
            }

            // Category 3: PlayCardPowered — allowed during rest (FAQ S3).
            enumerate_powered_card(state, player_idx, &entry, card_mode, &mut powered_actions);
        }

        // Category 4: PlayCardSideways.
        if !allowed_sideways.is_empty()
            && effective_sideways_value_for_card(state, player_idx, &card_def, is_wound) > 0
        {
            for &sideways_as in &allowed_sideways {
                sideways_actions.push(LegalAction::PlayCardSideways {
                    hand_index,
                    card_id: card_id.clone(),
                    sideways_as,
                });
            }
        }
    }

    actions.extend(basic_actions);
    actions.extend(powered_actions);
    actions.extend(sideways_actions);
}

fn enumerate_powered_card(
    state: &GameState,
    player_idx: usize,
    entry: &HandCardEntry<'_>,
    mode: CardEnumerationMode,
    powered_actions: &mut Vec<LegalAction>,
) {
    if matches!(entry.card_def.powered_by, PoweredBy::None) {
        return;
    }

    // Time Bending chain / flipped-token prevention: cannot play Space Bending powered
    // during a time-bent turn or when extra turns are forbidden (flipped token / Step 8 invitee).
    let time_bending_blocked = entry.card_id.as_str() == CARD_SPACE_BENDING
        && crate::cooperative_assault::is_time_bending_blocked(state, player_idx);
    let powered_effect = crate::skills::skills_complex::apply_shapeshift_for_card(
        state,
        player_idx,
        entry.card_id.as_str(),
        &entry.card_def.powered_effect,
    );
    if time_bending_blocked
        || mode.is_effect_dominated(
            &powered_effect,
            entry.card_def.powered_categories,
            matches!(powered_effect, std::borrow::Cow::Owned(_)),
        )
        || !is_effect_playable_with_ctx(
            state,
            player_idx,
            entry.hand_index,
            &powered_effect,
            mode.combat_ctx(),
            Some(entry.card_id.as_str()),
        )
    {
        return;
    }

    match entry.card_def.powered_by {
        PoweredBy::Single(..) | PoweredBy::Either(..) | PoweredBy::AnyBasic => {
            for color in entry.card_def.powered_by.allowed_colors() {
                if can_pay_from_hand(
                    state,
                    player_idx,
                    entry.card_def,
                    EffectMode::Powered,
                    Some(color),
                    Some(entry.hand_index),
                ) {
                    powered_actions.push(LegalAction::PlayCardPowered {
                        hand_index: entry.hand_index,
                        card_id: entry.card_id.clone(),
                        mana_color: Some(color),
                    });
                }
            }
        }
        PoweredBy::Free => {
            if can_pay_from_hand(
                state,
                player_idx,
                entry.card_def,
                EffectMode::Powered,
                None,
                Some(entry.hand_index),
            ) {
                powered_actions.push(LegalAction::PlayCardPowered {
                    hand_index: entry.hand_index,
                    card_id: entry.card_id.clone(),
                    mana_color: None,
                });
            }
        }
        PoweredBy::None => {}
    }
}

/// Effective sideways value for a card, gating wounds behind `WoundsPlayableSideways`.
fn effective_sideways_value_for_card(
    state: &GameState,
    player_idx: usize,
    card_def: &CardDefinition,
    is_wound: bool,
) -> u32 {
    if is_wound && !is_rule_active(state, player_idx, RuleOverride::WoundsPlayableSideways) {
        return 0;
    }
    get_effective_sideways_value_for_powered_by(
        state,
        player_idx,
        is_wound,
        card_def.card_type,
        card_def.powered_by,
    )
}

#[cfg(test)]
pub(super) fn is_effect_playable_for_enumeration(
    state: &GameState,
    player_idx: usize,
    source_hand_index: usize,
    effect: &CardEffect,
    combat_phase: Option<CombatPhase>,
) -> bool {
    let combat_ctx =
        combat_phase.map(|phase| CombatPlayabilityContext::from_state(state, player_idx, phase));
    is_effect_playable_with_ctx(
        state,
        player_idx,
        source_hand_index,
        effect,
        combat_ctx.as_ref(),
        None,
    )
}

fn is_effect_playable_with_ctx(
    state: &GameState,
    player_idx: usize,
    source_hand_index: usize,
    effect: &CardEffect,
    combat_ctx: Option<&CombatPlayabilityContext>,
    source_card_id: Option<&str>,
) -> bool {
    match effect {
        CardEffect::CardBoost { .. } => has_playable_card_boost_target(
            state,
            player_idx,
            Some(source_hand_index),
            combat_ctx,
            None,
        ),
        _ => crate::effect_queue::is_resolvable_with_context(
            state,
            player_idx,
            effect,
            Some(source_hand_index),
            source_card_id,
        ),
    }
}

/// Whether `effect` is dominated/prohibited in the given combat phase (e.g.
/// Healing in combat, Tornado/`defeat_only` outside Attack, attacks in Block).
pub(crate) fn is_combat_effect_dominated(
    state: &GameState,
    player_idx: usize,
    combat_phase: CombatPhase,
    effect: &CardEffect,
) -> bool {
    CombatPlayabilityContext::from_state(state, player_idx, combat_phase)
        .is_card_effect_dominated(effect, &[])
}

/// Whether `player.hand` contains any other Basic/Advanced Action card that could
/// potentially be targeted by `CardBoost`.
pub(crate) fn has_any_action_card_boost_target(
    state: &GameState,
    player_idx: usize,
    source_hand_index: Option<usize>,
) -> bool {
    state.players[player_idx]
        .hand
        .iter()
        .enumerate()
        .any(|(idx, card_id)| {
            source_hand_index != Some(idx)
                && get_card(card_id.as_str()).is_some_and(|def| {
                    matches!(
                        def.card_type,
                        DeedCardType::BasicAction | DeedCardType::AdvancedAction
                    )
                })
        })
}

/// Whether `player.hand` contains a playable `CardBoost` target after spending
/// `booster_payment` to pay for the `CardBoost` card itself.
pub(crate) fn has_playable_card_boost_target_for_payment(
    state: &GameState,
    player_idx: usize,
    source_hand_index: Option<usize>,
    booster_payment: Option<&CardManaPayment>,
) -> bool {
    let combat_ctx = crate::pvp::combat_phase_for_state(state)
        .map(|phase| CombatPlayabilityContext::from_state(state, player_idx, phase));
    has_playable_card_boost_target(
        state,
        player_idx,
        source_hand_index,
        combat_ctx.as_ref(),
        booster_payment,
    )
}

/// Return `(hand_index, powered_effect)` for every hand card eligible as a `CardBoost`
/// target at execution time (after the booster card and its mana payment have been spent).
pub(crate) fn eligible_card_boost_targets(
    state: &GameState,
    player_idx: usize,
) -> Vec<(usize, CardEffect)> {
    let combat_ctx = crate::pvp::combat_phase_for_state(state)
        .map(|phase| CombatPlayabilityContext::from_state(state, player_idx, phase));
    (0..state.players[player_idx].hand.len())
        .filter_map(|target_hand_index| {
            eligible_card_boost_target_effect(
                state,
                player_idx,
                target_hand_index,
                None,
                combat_ctx.as_ref(),
                None,
            )
            .map(|effect| (target_hand_index, effect))
        })
        .collect()
}

fn has_playable_card_boost_target(
    state: &GameState,
    player_idx: usize,
    source_hand_index: Option<usize>,
    combat_ctx: Option<&CombatPlayabilityContext>,
    booster_payment: Option<&CardManaPayment>,
) -> bool {
    (0..state.players[player_idx].hand.len()).any(|target_hand_index| {
        eligible_card_boost_target_effect(
            state,
            player_idx,
            target_hand_index,
            source_hand_index,
            combat_ctx,
            booster_payment,
        )
        .is_some()
    })
}

/// Evaluate whether `player.hand[target_hand_index]` is an eligible `CardBoost` target,
/// returning its Shapeshift-resolved powered effect if playable.
///
/// Shared by legal-action enumeration (`has_playable_card_boost_target`) and effect
/// execution (`apply_card_boost`) to guarantee strict eligibility parity.
fn eligible_card_boost_target_effect(
    state: &GameState,
    player_idx: usize,
    target_hand_index: usize,
    source_hand_index: Option<usize>,
    combat_ctx: Option<&CombatPlayabilityContext>,
    booster_payment: Option<&CardManaPayment>,
) -> Option<CardEffect> {
    if source_hand_index == Some(target_hand_index) {
        return None;
    }

    let player = &state.players[player_idx];
    let target_card_id = player.hand.get(target_hand_index)?;
    let target_def = get_card(target_card_id.as_str())?;

    // CardBoost can target only action cards (not wounds/spells/artifacts).
    if !matches!(
        target_def.card_type,
        DeedCardType::BasicAction | DeedCardType::AdvancedAction
    ) {
        return None;
    }

    let target_powered = crate::skills::skills_complex::apply_shapeshift_for_card(
        state,
        player_idx,
        target_card_id.as_str(),
        &target_def.powered_effect,
    );

    // Powered target effect itself must be resolvable in current context
    // and remain resource-payable after spending the booster's payment.
    if !crate::effect_queue::is_resolvable_with_context(
        state,
        player_idx,
        &target_powered,
        source_hand_index.or(Some(target_hand_index)),
        Some(target_card_id.as_str()),
    ) || booster_payment.is_some_and(|payment| {
        !payment_preserves_effect_resources(state, player_idx, &target_powered, payment)
    }) {
        return None;
    }

    // In combat, respect combat-forbidden rules (including CardCategory::Combat Choice
    // relaxation for One With The Land) and current-phase domination.
    if let Some(ctx) = combat_ctx {
        if ctx.is_card_effect_dominated(&target_powered, target_def.powered_categories) {
            return None;
        }
    }

    // For discard-cost targets, both source and target leave hand before
    // resolving the boosted powered effect. Ensure costs remain payable.
    let remaining_hand: Vec<CardId> = player
        .hand
        .iter()
        .enumerate()
        .filter_map(|(idx, id)| {
            (source_hand_index != Some(idx) && idx != target_hand_index).then_some(id.clone())
        })
        .collect();

    discard_costs_payable_with_hand(&target_powered, &remaining_hand)
        .then(|| target_powered.into_owned())
}

pub(super) fn discard_costs_payable_with_hand(
    effect: &CardEffect,
    remaining_hand: &[CardId],
) -> bool {
    match effect {
        CardEffect::DiscardCost {
            count,
            filter_wounds,
            wounds_only,
            then_effect,
        } => {
            let eligible = remaining_hand
                .iter()
                .filter(|id| {
                    let is_wound = id.as_str() == CARD_WOUND;
                    if *wounds_only {
                        is_wound
                    } else if *filter_wounds {
                        !is_wound
                    } else {
                        true
                    }
                })
                .count() as u32;
            eligible >= *count && discard_costs_payable_with_hand(then_effect, remaining_hand)
        }
        CardEffect::DiscardForCrystal { optional } => {
            *optional || remaining_hand.iter().any(|id| id.as_str() != CARD_WOUND)
        }
        CardEffect::Training { .. }
        | CardEffect::MaximalEffect { .. }
        | CardEffect::CardBoost { .. } => {
            !crate::effect_queue::eligible_action_hand_indices(remaining_hand).is_empty()
        }
        CardEffect::DiscardForAttack {
            attacks_by_color, ..
        } => crate::effect_queue::has_eligible_discard_for_attack_card(
            remaining_hand,
            None,
            attacks_by_color,
        ),
        CardEffect::Choice { options } => options
            .iter()
            .any(|option| discard_costs_payable_with_hand(option, remaining_hand)),
        CardEffect::Compound { effects } => effects
            .iter()
            .any(|sub| discard_costs_payable_with_hand(sub, remaining_hand)),
        CardEffect::Conditional {
            then_effect,
            else_effect,
            ..
        } => {
            discard_costs_payable_with_hand(then_effect, remaining_hand)
                || else_effect.as_ref().is_some_and(|else_branch| {
                    discard_costs_payable_with_hand(else_branch, remaining_hand)
                })
        }
        CardEffect::Scaling { base_effect, .. } => {
            discard_costs_payable_with_hand(base_effect, remaining_hand)
        }
        _ => true,
    }
}

// =============================================================================
// Exhaustive CardEffect classification & traversal
// =============================================================================

/// Exhaustive semantic classification of non-structural `CardEffect` leaves
/// for enumeration-time playability and phase-domination pruning.
///
/// Every non-structural `CardEffect` variant maps explicitly here with no wildcard
/// catch-all, so introducing a new `CardEffect` forces an explicit classification.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum EffectLeafClass {
    /// Pure influence (`GainInfluence`).
    Influence,
    /// Influence paired with healing/refresh conversion (`PeacefulMomentAction`):
    /// not pure-influence outside combat, gated by `InfluenceCardsInCombat` in combat.
    InfluenceWithUtility,
    /// Pure movement (`GainMove`, `SongOfWindPowered`).
    Move,
    /// Direct attack of a specific `CombatType` (`bow_resolved` distinguishes already-split
    /// *Bow of Starsdawn* choice options so ineffective Ranged options stay filtered out).
    Attack {
        combat_type: CombatType,
        bow_resolved: bool,
    },
    /// Ranged/general attack spells (`ManaBolt`, `PureMagic`): useful in RangedSiege & Attack.
    RangedOrMeleeSpellAttack,
    /// Block (`GainBlock`, `ColdToughnessBlock`): useful in Block only.
    Block,
    /// Healing (`GainHealing`): useless in combat, non-influence/non-move outside combat.
    Healing,
    /// `Disease`: neutral for move/influence gating; useful in Block and Attack, not RangedSiege.
    Disease,
    /// `WingsOfNight` / `BannerOfFearPowered` / `SkipBlockAndDamage`: skips enemy attacks — Block only in PvP, RangedSiege & Block in PvE.
    SkipEnemyAttack,
    /// `PossessEnemy`: Block only in PvP, all combat phases in PvE.
    PossessEnemy,
    /// `DodgeAndWeave`: RangedSiege, Block, and Attack (gated by Gate 2 on pre-attack wounds).
    DodgeAndWeave,
    /// `SelectCombatEnemy`: defeat-only templates (e.g. Whirlwind powered) are Attack-phase only;
    /// `skip_attack` templates are Block-only in PvP; attack-reduction-only templates are pruned in Attack.
    SelectCombatEnemy {
        defeat_only: bool,
        skip_attack: bool,
        attack_reduction_only: bool,
    },
    /// `SelectCombatEnemy` / `ApplyModifier` that only strips enemy fortifications or
    /// resistances (blocked by `ArcaneImmunity`).
    StripFortificationOrResistance,
    /// Always-useful resource/card-flow effects (`GainMana`, `DrawCards`, `CardBoost`).
    ResourceFlow,
    /// Neutral for move/influence gating outside combat, yet tactically useful in all combat phases
    /// (`GainCrystal`, `ConvertManaToCrystal`, `ApplyModifier`, `FamePerEnemyDefeated`,
    /// `ActivateBannerProtection`, `ReadyUnit`, `GrantWoundImmunity`, `RushOfAdrenaline`,
    /// `EnergyFlow { heal: false }`).
    NeutralCombatUseful,
    /// Neutral for move/influence gating; useful in `RangedSiege` and `Block`, not `Attack`
    /// (`SelectUnitForModifier`).
    NeutralPreAttack,
    /// Neutral for move/influence gating and not tactically useful on its own in combat
    /// (`ChangeReputation`, `GainFame`, `TakeWound`, `Noop`, `Cure`, `HealUnit`,
    /// `EnergyFlow { heal: true }`, non-combat unit/hand-limit effects).
    Neutral,
    /// Multi-purpose or complex special effects: never pure-move or pure-influence, and
    /// conservatively kept playable across all combat phases.
    SpecialAlwaysPlayable,
}

impl EffectLeafClass {
    fn is_influence_leaf(self) -> bool {
        matches!(self, Self::Influence)
    }

    fn allows_influence_only(self) -> bool {
        matches!(
            self,
            Self::Influence
                | Self::Disease
                | Self::NeutralCombatUseful
                | Self::NeutralPreAttack
                | Self::Neutral
        )
    }

    fn is_move_leaf(self) -> bool {
        matches!(self, Self::Move)
    }

    fn allows_move_only(self) -> bool {
        matches!(
            self,
            Self::Move
                | Self::Disease
                | Self::NeutralCombatUseful
                | Self::NeutralPreAttack
                | Self::Neutral
        )
    }

    fn is_combat_leaf(self) -> bool {
        matches!(
            self,
            Self::Attack { .. }
                | Self::RangedOrMeleeSpellAttack
                | Self::Block
                | Self::SkipEnemyAttack
                | Self::PossessEnemy
                | Self::DodgeAndWeave
                | Self::SelectCombatEnemy { .. }
                | Self::StripFortificationOrResistance
        )
    }

    fn allows_combat_only(self) -> bool {
        self.is_combat_leaf() || matches!(self, Self::Disease | Self::Neutral)
    }

    /// Whether a single leaf provides tactical value in the given combat phase and state.
    fn is_useful_in_combat_phase(self, ctx: &CombatPlayabilityContext) -> bool {
        match ctx.phase {
            CombatPhase::RangedSiege => match self {
                Self::Attack {
                    combat_type: CombatType::Siege,
                    ..
                } => true,
                Self::Attack {
                    combat_type: CombatType::Ranged,
                    bow_resolved,
                } => {
                    if bow_resolved {
                        !(ctx.siege_only || ctx.pve_ranged_blocked) || ctx.has_siege_add
                    } else {
                        !ctx.siege_only || ctx.has_ranged_to_siege
                    }
                }
                Self::Attack {
                    combat_type: CombatType::Melee,
                    ..
                } => {
                    if ctx.siege_only {
                        ctx.has_siege_add
                    } else {
                        ctx.has_attack_conversion || ctx.allow_single_card_ranged
                    }
                }
                Self::RangedOrMeleeSpellAttack
                | Self::ResourceFlow
                | Self::NeutralCombatUseful
                | Self::NeutralPreAttack
                | Self::SpecialAlwaysPlayable
                | Self::DodgeAndWeave => true,
                Self::SkipEnemyAttack | Self::PossessEnemy => !ctx.is_pvp,
                Self::SelectCombatEnemy {
                    defeat_only,
                    skip_attack,
                    ..
                } => !(defeat_only || (skip_attack && ctx.is_pvp)),
                Self::StripFortificationOrResistance => ctx.has_non_arcane_immune_enemy,
                Self::Move => ctx.move_cards_in_combat,
                Self::Influence | Self::InfluenceWithUtility => ctx.influence_cards_in_combat,
                Self::Block | Self::Healing | Self::Disease | Self::Neutral => false,
            },
            CombatPhase::Block => match self {
                Self::Block
                | Self::Disease
                | Self::SkipEnemyAttack
                | Self::PossessEnemy
                | Self::DodgeAndWeave
                | Self::ResourceFlow
                | Self::NeutralCombatUseful
                | Self::NeutralPreAttack
                | Self::SpecialAlwaysPlayable => true,
                Self::SelectCombatEnemy { defeat_only, .. } => !defeat_only,
                Self::StripFortificationOrResistance => ctx.has_non_arcane_immune_enemy,
                Self::Move => ctx.has_cumbersome_enemy || ctx.move_cards_in_combat,
                Self::Influence | Self::InfluenceWithUtility => ctx.influence_cards_in_combat,
                Self::Attack { .. }
                | Self::RangedOrMeleeSpellAttack
                | Self::Healing
                | Self::Neutral => false,
            },
            CombatPhase::Attack => match self {
                Self::Attack { .. }
                | Self::RangedOrMeleeSpellAttack
                | Self::Disease
                | Self::DodgeAndWeave
                | Self::ResourceFlow
                | Self::NeutralCombatUseful
                | Self::SpecialAlwaysPlayable => true,
                Self::PossessEnemy => !ctx.is_pvp,
                Self::SelectCombatEnemy {
                    skip_attack,
                    attack_reduction_only,
                    ..
                } => !(attack_reduction_only || (skip_attack && ctx.is_pvp)),
                Self::StripFortificationOrResistance => ctx.has_non_arcane_immune_enemy,
                Self::Influence
                | Self::InfluenceWithUtility
                | Self::Move
                | Self::Block
                | Self::Healing
                | Self::SkipEnemyAttack
                | Self::NeutralPreAttack
                | Self::Neutral => false,
            },
            CombatPhase::AssignDamage => true,
        }
    }
}

enum ClassifiedEffect<'a> {
    Leaf(EffectLeafClass),
    Compound(&'a [CardEffect]),
    Choice(&'a [CardEffect]),
    Conditional {
        then_effect: &'a CardEffect,
        else_effect: Option<&'a CardEffect>,
    },
    Scaling(&'a CardEffect),
    DiscardCost(&'a CardEffect),
    DiscardForBonus(&'a [CardEffect]),
    DiscardForAttack(&'a [(BasicManaColor, CardEffect)]),
}

/// Exhaustively decompose a `CardEffect` into either its structural children or its leaf class.
///
/// Intentionally contains no wildcard arm so any new `CardEffect` variant must be classified here.
fn classify_effect(effect: &CardEffect) -> ClassifiedEffect<'_> {
    match effect {
        // === Structural wrappers ===
        CardEffect::Compound { effects } => ClassifiedEffect::Compound(effects),
        CardEffect::Choice { options } => ClassifiedEffect::Choice(options),
        CardEffect::Conditional {
            then_effect,
            else_effect,
            ..
        } => ClassifiedEffect::Conditional {
            then_effect,
            else_effect: else_effect.as_deref(),
        },
        CardEffect::Scaling { base_effect, .. } => ClassifiedEffect::Scaling(base_effect),
        CardEffect::DiscardCost { then_effect, .. } => ClassifiedEffect::DiscardCost(then_effect),
        CardEffect::DiscardForBonus { choice_options, .. } => {
            ClassifiedEffect::DiscardForBonus(choice_options)
        }
        CardEffect::DiscardForAttack {
            attacks_by_color, ..
        } => ClassifiedEffect::DiscardForAttack(attacks_by_color),

        // === Influence leaves ===
        CardEffect::GainInfluence { .. }
        | CardEffect::ApplyModifier {
            effect: ModifierEffect::RecruitDiscount { .. },
            ..
        } => ClassifiedEffect::Leaf(EffectLeafClass::Influence),
        CardEffect::PeacefulMomentAction { .. }
        | CardEffect::ReadyUnitsForInfluence { .. }
        | CardEffect::ApplyModifier {
            effect: ModifierEffect::LearningDiscount { .. },
            ..
        } => ClassifiedEffect::Leaf(EffectLeafClass::InfluenceWithUtility),

        // === Movement leaves ===
        CardEffect::GainMove { .. }
        | CardEffect::DruidicStaffMove
        | CardEffect::SongOfWindPowered { .. }
        | CardEffect::SelectHexForCostReduction { .. }
        | CardEffect::SelectTerrainForCostReduction { .. } => {
            ClassifiedEffect::Leaf(EffectLeafClass::Move)
        }

        // === Combat attack / block / targeting leaves ===
        CardEffect::GainAttack { combat_type, .. }
        | CardEffect::AttackWithDefeatBonus { combat_type, .. }
        | CardEffect::DiscardCardsForAttack { combat_type, .. } => {
            ClassifiedEffect::Leaf(EffectLeafClass::Attack {
                combat_type: *combat_type,
                bow_resolved: false,
            })
        }
        CardEffect::GainAttackBowResolved { combat_type, .. } => {
            ClassifiedEffect::Leaf(EffectLeafClass::Attack {
                combat_type: *combat_type,
                bow_resolved: true,
            })
        }
        CardEffect::ManaBolt { .. } | CardEffect::PureMagic { .. } => {
            ClassifiedEffect::Leaf(EffectLeafClass::RangedOrMeleeSpellAttack)
        }
        CardEffect::GainBlock { .. }
        | CardEffect::TerrainBasedBlock { .. }
        | CardEffect::ApplyModifier {
            effect: ModifierEffect::ColdToughnessBlock { .. },
            ..
        } => ClassifiedEffect::Leaf(EffectLeafClass::Block),
        CardEffect::GainHealing { .. } | CardEffect::ThrowAwayWoundFromDiscard => {
            ClassifiedEffect::Leaf(EffectLeafClass::Healing)
        }
        CardEffect::Disease => ClassifiedEffect::Leaf(EffectLeafClass::Disease),
        CardEffect::WingsOfNight
        | CardEffect::BannerOfFearPowered
        | CardEffect::SkipBlockAndDamage => {
            ClassifiedEffect::Leaf(EffectLeafClass::SkipEnemyAttack)
        }
        CardEffect::PossessEnemy => ClassifiedEffect::Leaf(EffectLeafClass::PossessEnemy),
        CardEffect::DodgeAndWeave { .. } => ClassifiedEffect::Leaf(EffectLeafClass::DodgeAndWeave),
        CardEffect::SelectCombatEnemy { template } => {
            if is_strip_fortification_or_resistance_template(template) {
                ClassifiedEffect::Leaf(EffectLeafClass::StripFortificationOrResistance)
            } else {
                ClassifiedEffect::Leaf(EffectLeafClass::SelectCombatEnemy {
                    defeat_only: template.defeat,
                    skip_attack: template.skip_attack,
                    attack_reduction_only: is_attack_reduction_only_template(template),
                })
            }
        }

        // === Resource / card-flow leaves ===
        CardEffect::GainMana { .. }
        | CardEffect::DrawCards { .. }
        | CardEffect::CardBoost { .. } => ClassifiedEffect::Leaf(EffectLeafClass::ResourceFlow),

        // === Neutral leaves that are still useful in all combat phases ===
        CardEffect::ApplyModifier { effect, scope, .. }
            if matches!(
                scope,
                ModifierScope::AllEnemies | ModifierScope::OneEnemy { .. }
            ) && matches!(
                effect,
                ModifierEffect::AbilityNullifier {
                    ability: Some(EnemyAbilityType::Fortified),
                    ignore_arcane_immunity: false,
                } | ModifierEffect::RemoveResistances
                    | ModifierEffect::RemovePhysicalResistance
                    | ModifierEffect::RemoveFireResistance
                    | ModifierEffect::RemoveIceResistance
            ) =>
        {
            ClassifiedEffect::Leaf(EffectLeafClass::StripFortificationOrResistance)
        }
        CardEffect::GainCrystal { .. }
        | CardEffect::ConvertManaToCrystal
        | CardEffect::ApplyModifier { .. }
        | CardEffect::FamePerEnemyDefeated { .. }
        | CardEffect::ActivateBannerProtection
        | CardEffect::ReadyUnit { .. }
        | CardEffect::GrantWoundImmunity
        | CardEffect::RushOfAdrenaline { .. }
        | CardEffect::EnergyFlow { heal: false } => {
            ClassifiedEffect::Leaf(EffectLeafClass::NeutralCombatUseful)
        }
        CardEffect::SelectUnitForModifier { .. } => {
            ClassifiedEffect::Leaf(EffectLeafClass::NeutralPreAttack)
        }

        // === Neutral leaves (no move/influence gating, not tactically useful alone in combat) ===
        CardEffect::ChangeReputation { .. }
        | CardEffect::GainFame { .. }
        | CardEffect::TakeWound
        | CardEffect::Noop
        | CardEffect::HandLimitBonus { .. }
        | CardEffect::HealUnit { .. }
        | CardEffect::ReadyAllUnits
        | CardEffect::HealAllUnits
        | CardEffect::EnergyFlow { heal: true }
        | CardEffect::ReadyUnitsBudget { .. }
        | CardEffect::RollDieForWound { .. }
        | CardEffect::Cure { .. } => ClassifiedEffect::Leaf(EffectLeafClass::Neutral),

        // === Complex / multi-purpose special leaves ===
        CardEffect::ScheduleEndTurn { .. }
        | CardEffect::ManaDrawPowered { .. }
        | CardEffect::Decompose { .. }
        | CardEffect::Training { .. }
        | CardEffect::MaximalEffect { .. }
        | CardEffect::DiscardForCrystal { .. }
        | CardEffect::Sacrifice
        | CardEffect::ManaClaim { .. }
        | CardEffect::PowerOfCrystalsBasic
        | CardEffect::PowerOfCrystalsPowered { .. }
        | CardEffect::CrystalMasteryBasic
        | CardEffect::CrystalMasteryPowered
        | CardEffect::ManaStormBasic
        | CardEffect::ManaStormPowered
        | CardEffect::SpellForgeBasic
        | CardEffect::SpellForgePowered
        | CardEffect::MagicTalentBasic
        | CardEffect::MagicTalentPowered
        | CardEffect::BloodOfAncientsBasic
        | CardEffect::BloodOfAncientsPowered
        | CardEffect::PeacefulMomentConvert { .. }
        | CardEffect::ManaMeltdown { .. }
        | CardEffect::MindRead { .. }
        | CardEffect::CallToArms
        | CardEffect::FreeRecruit
        | CardEffect::Meditation { .. }
        | CardEffect::RollForCrystals { .. }
        | CardEffect::BookOfWisdom { .. }
        | CardEffect::TomeOfAllSpells { .. }
        | CardEffect::CircletOfProficiencyBasic
        | CardEffect::ResolveCircletBasicSkill { .. }
        | CardEffect::CircletOfProficiencyPowered
        | CardEffect::MysteriousBox
        | CardEffect::DruidicStaffBasic
        | CardEffect::DruidicStaffPowered
        | CardEffect::Other { .. } => {
            ClassifiedEffect::Leaf(EffectLeafClass::SpecialAlwaysPlayable)
        }
    }
}

#[derive(Debug, Clone, Copy)]
struct PureUtilitySummary {
    has_target: bool,
    all_allowed: bool,
}

impl PureUtilitySummary {
    const NONE: Self = Self {
        has_target: false,
        all_allowed: true,
    };

    const REJECTED: Self = Self {
        has_target: false,
        all_allowed: false,
    };

    fn combine(self, other: Self) -> Self {
        Self {
            has_target: self.has_target || other.has_target,
            all_allowed: self.all_allowed && other.all_allowed,
        }
    }

    fn is_pure(self) -> bool {
        self.has_target && self.all_allowed
    }
}

fn analyze_pure_utility(
    effect: &CardEffect,
    is_target: fn(EffectLeafClass) -> bool,
    is_allowed: fn(EffectLeafClass) -> bool,
) -> PureUtilitySummary {
    match classify_effect(effect) {
        ClassifiedEffect::Leaf(class) => PureUtilitySummary {
            has_target: is_target(class),
            all_allowed: is_allowed(class),
        },
        ClassifiedEffect::Compound(effects) => effects.iter().fold(
            PureUtilitySummary::NONE,
            |acc, sub| acc.combine(analyze_pure_utility(sub, is_target, is_allowed)),
        ),
        ClassifiedEffect::Choice(options) => options.iter().fold(
            PureUtilitySummary::NONE,
            |acc, opt| acc.combine(analyze_pure_utility(opt, is_target, is_allowed)),
        ),
        ClassifiedEffect::Conditional {
            then_effect,
            else_effect,
        } => {
            let then_summary = analyze_pure_utility(then_effect, is_target, is_allowed);
            match else_effect {
                Some(else_branch) => {
                    then_summary.combine(analyze_pure_utility(else_branch, is_target, is_allowed))
                }
                None => then_summary,
            }
        }
        ClassifiedEffect::Scaling(base_effect) | ClassifiedEffect::DiscardCost(base_effect) => {
            analyze_pure_utility(base_effect, is_target, is_allowed)
        }
        // DiscardForBonus can cycle wounds/cards alongside multiple resource options;
        // DiscardForAttack always produces attacks — neither is pure move or pure influence.
        ClassifiedEffect::DiscardForBonus(_) | ClassifiedEffect::DiscardForAttack(_) => {
            PureUtilitySummary::REJECTED
        }
    }
}

/// Returns true if the effect tree produces only influence (no move/attack/block/other value)
/// AND contains at least one influence-producing leaf.
///
/// Used to suppress basic/powered card plays for pure-influence cards when not at a site
/// (`!IS_INTERACTING`), since influence is useless outside site interactions.
///
/// Purely neutral effects (e.g. Cure, ConvertManaToCrystal) return false — they should
/// always be available regardless of interaction mode.
pub(crate) fn is_influence_only(effect: &CardEffect) -> bool {
    analyze_pure_utility(
        effect,
        EffectLeafClass::is_influence_leaf,
        EffectLeafClass::allows_influence_only,
    )
    .is_pure()
}

/// If `effect` is composed solely of `ReadyUnitsForInfluence` paired with
/// influence/neutral leaves (no move/attack/block/etc.), returns the maximum
/// `max_level` across its `ReadyUnitsForInfluence` leaves.
///
/// Outside site interaction (with no explore-with-influence or Learning discount),
/// such an effect (e.g. *Ruthless Coercion* powered) is pruned unless the player
/// controls at least one Maze-allowed spent unit at or below that level.
fn ready_units_for_influence_max_level(effect: &CardEffect) -> Option<u8> {
    fn visit(effect: &CardEffect, max_level: &mut Option<u8>) -> bool {
        match effect {
            CardEffect::ReadyUnitsForInfluence { max_level: cap, .. } => {
                *max_level = Some(max_level.map_or(*cap, |prev| prev.max(*cap)));
                true
            }
            CardEffect::Compound { effects } => effects.iter().all(|e| visit(e, max_level)),
            CardEffect::Choice { options } => options.iter().all(|o| visit(o, max_level)),
            CardEffect::Conditional {
                then_effect,
                else_effect,
                ..
            } => {
                visit(then_effect, max_level)
                    && else_effect.as_deref().is_none_or(|e| visit(e, max_level))
            }
            CardEffect::Scaling { base_effect, .. }
            | CardEffect::DiscardCost {
                then_effect: base_effect,
                ..
            } => visit(base_effect, max_level),
            other => match classify_effect(other) {
                ClassifiedEffect::Leaf(class) => class.allows_influence_only(),
                _ => false,
            },
        }
    }

    let mut max_level = None;
    if visit(effect, &mut max_level) {
        max_level
    } else {
        None
    }
}

/// Returns true if the effect tree produces only movement (no influence/attack/block/other value)
/// AND contains at least one move-producing leaf.
///
/// Used to suppress basic/powered card plays for pure-move cards when at a site
/// (`IS_INTERACTING`), resting, or after taking an action, since movement is useless there.
pub(super) fn is_move_only(effect: &CardEffect) -> bool {
    analyze_pure_utility(
        effect,
        EffectLeafClass::is_move_leaf,
        EffectLeafClass::allows_move_only,
    )
    .is_pure()
}

fn is_effect_combat_only(effect: &CardEffect) -> bool {
    analyze_pure_utility(
        effect,
        EffectLeafClass::is_combat_leaf,
        EffectLeafClass::allows_combat_only,
    )
    .is_pure()
}

fn is_non_combat_unit_leaf(effect: &CardEffect) -> bool {
    matches!(
        effect,
        CardEffect::HealAllUnits | CardEffect::ReadyAllUnits
    )
}

fn is_combat_forbidden_leaf(effect: &CardEffect) -> bool {
    matches!(
        effect,
        CardEffect::GainHealing { .. }
            | CardEffect::HealUnit { .. }
            | CardEffect::Cure { .. }
            | CardEffect::EnergyFlow { heal: true }
    ) || is_non_combat_unit_leaf(effect)
}

fn contains_primary_leaf(effect: &CardEffect, predicate: fn(&CardEffect) -> bool) -> bool {
    match effect {
        e if predicate(e) => true,
        CardEffect::Choice { options } => options.iter().any(predicate),
        CardEffect::Compound { effects } => effects.iter().any(predicate),
        _ => false,
    }
}

/// Returns true if the effect tree contains a combat-forbidden effect
/// (`GainHealing`, `HealUnit`, `Cure`, `EnergyFlow { heal: true }`, `HealAllUnits`, or
/// `ReadyAllUnits`) as a primary component.
/// Cards/choices with these effects cannot be played face-up in combat (MK rules).
/// Checks top-level effects and direct Choice/Compound children only — does not flag cards
/// where the effect is deeply nested in a Conditional/Scaling subtree.
pub(super) fn contains_combat_forbidden_effect(effect: &CardEffect) -> bool {
    contains_primary_leaf(effect, is_combat_forbidden_leaf)
}

fn is_attack_phase_only_leaf(effect: &CardEffect) -> bool {
    matches!(
        effect,
        CardEffect::SelectCombatEnemy { template } if template.defeat
    )
}

/// Returns true if the effect requires the Attack phase (e.g. Tornado or Disintegrate).
fn contains_attack_phase_only_effect(effect: &CardEffect) -> bool {
    match effect {
        e if is_attack_phase_only_leaf(e) => true,
        CardEffect::Compound { effects } => effects.iter().any(is_attack_phase_only_leaf),
        _ => false,
    }
}

/// Whether a `SelectEnemyTemplate` only reduces enemy attack (no other effects).
fn is_attack_reduction_only_template(template: &SelectEnemyTemplate) -> bool {
    template.attack_change < 0
        && !template.skip_attack
        && template.armor_change == 0
        && template.fortified_armor_change.is_none()
        && !template.armor_per_resistance
        && !template.nullify_fortified
        && !template.remove_resistances
        && !template.remove_fire_resistance
        && !template.defeat_if_blocked
        && !template.defeat
        && !template.nullify_all_attack_abilities
        && !template.damage_redirect_from_unit
        && template.bundled_ranged_attack == 0
}

/// Whether a `SelectEnemyTemplate` only strips fortifications or resistances (no other actions).
fn is_strip_fortification_or_resistance_template(template: &SelectEnemyTemplate) -> bool {
    (template.nullify_fortified || template.remove_resistances)
        && !template.defeat
        && !template.nullify_all_attack_abilities
        && !template.skip_attack
        && template.armor_change == 0
        && template.fortified_armor_change.is_none()
        && !template.armor_per_resistance
        && template.attack_change == 0
        && !template.defeat_if_blocked
        && !template.damage_redirect_from_unit
        && template.bundled_ranged_attack == 0
        && !template.remove_fire_resistance
}

/// Whether `effects` is an Expose-style compound composed exclusively of
/// `StripFortificationOrResistance` leaves (directly or inside `Choice`) plus
/// `Attack(CombatType::Ranged)` leaves (with at least one of each).
fn is_expose_style_compound(effects: &[CardEffect]) -> bool {
    let mut has_strip = false;
    let mut has_ranged_attack = false;
    for sub in effects {
        match classify_effect(sub) {
            ClassifiedEffect::Leaf(EffectLeafClass::StripFortificationOrResistance) => {
                has_strip = true;
            }
            ClassifiedEffect::Leaf(EffectLeafClass::Attack {
                combat_type: CombatType::Ranged,
                ..
            }) => {
                has_ranged_attack = true;
            }
            ClassifiedEffect::Choice(options)
                if !options.is_empty()
                    && options.iter().all(|opt| {
                        matches!(
                            classify_effect(opt),
                            ClassifiedEffect::Leaf(EffectLeafClass::StripFortificationOrResistance)
                        )
                    }) =>
            {
                has_strip = true;
            }
            _ => return false,
        }
    }
    has_strip && has_ranged_attack
}

/// Returns true if the effect tree contains at least one leaf that provides tactical value
/// during the combat phase described by `ctx`.
///
/// This is an *enumeration-level* filter — once a card or choice is played, the effect queue
/// resolves normally (no filtering at drain time).
fn has_combat_useful_leaf(effect: &CardEffect, ctx: &CombatPlayabilityContext) -> bool {
    match classify_effect(effect) {
        ClassifiedEffect::Leaf(class) => class.is_useful_in_combat_phase(ctx),
        ClassifiedEffect::Compound(effects) => {
            if ctx.phase == CombatPhase::RangedSiege && is_expose_style_compound(effects) {
                return ctx.has_ranged_hittable_enemy || ctx.has_non_arcane_immune_enemy;
            }
            effects.iter().any(|e| has_combat_useful_leaf(e, ctx))
        }
        ClassifiedEffect::Choice(options) => options.iter().any(|o| has_combat_useful_leaf(o, ctx)),
        ClassifiedEffect::Conditional {
            then_effect,
            else_effect,
        } => {
            has_combat_useful_leaf(then_effect, ctx)
                || else_effect.is_some_and(|e| has_combat_useful_leaf(e, ctx))
        }
        ClassifiedEffect::Scaling(base_effect) | ClassifiedEffect::DiscardCost(base_effect) => {
            has_combat_useful_leaf(base_effect, ctx)
        }
        ClassifiedEffect::DiscardForBonus(choice_options) => choice_options
            .iter()
            .any(|o| has_combat_useful_leaf(o, ctx)),
        ClassifiedEffect::DiscardForAttack(attacks_by_color) => attacks_by_color
            .iter()
            .any(|(_, attack)| has_combat_useful_leaf(attack, ctx)),
    }
}

/// Returns true if `effect` has no tactically useful leaf in the combat context `ctx`.
pub(super) fn is_dominated_in_combat(
    ctx: &CombatPlayabilityContext,
    effect: &CardEffect,
) -> bool {
    if ctx.phase == CombatPhase::AssignDamage {
        return false;
    }
    !has_combat_useful_leaf(effect, ctx)
}

/// Shared pending-option pruning helper used for `ActivePending::Choice` and
/// `ActivePending::DiscardForBonus`.
pub(crate) fn is_pending_option_dominated(
    option: &CardEffect,
    is_interacting: bool,
    allow_influence_outside_interaction: bool,
    combat_ctx: Option<&CombatPlayabilityContext>,
) -> bool {
    is_pending_option_dominated_with_categories(
        option,
        &[],
        is_interacting,
        allow_influence_outside_interaction,
        combat_ctx,
    )
}

/// Category-aware pending-option pruning helper for choices whose options represent
/// whole card effects (e.g. `ChoiceResolution::BoostTarget`), preserving
/// `CombatPlayabilityContext::is_card_effect_dominated`'s `CardCategory::Combat`
/// `Choice` relaxation.
pub(super) fn is_pending_option_dominated_with_categories(
    option: &CardEffect,
    categories: &[CardCategory],
    is_interacting: bool,
    allow_influence_outside_interaction: bool,
    combat_ctx: Option<&CombatPlayabilityContext>,
) -> bool {
    if let Some(ctx) = combat_ctx {
        ctx.is_card_effect_dominated(option, categories)
    } else {
        (!is_interacting && !allow_influence_outside_interaction && is_influence_only(option))
            || (is_interacting && is_move_only(option))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn effect_combat_only_agrees_with_basic_action_categories() {
        for &id in mk_data::cards::BASIC_ACTION_IDS
            .iter()
            .chain(mk_data::cards::HERO_CARD_IDS.iter())
        {
            let def = get_card(id).expect("basic/hero card ID must resolve");
            assert_eq!(
                is_effect_combat_only(&def.basic_effect),
                is_combat_only(def.basic_categories),
                "basic combat-only mismatch for {id}"
            );
            assert_eq!(
                is_effect_combat_only(&def.powered_effect),
                is_combat_only(def.powered_categories),
                "powered combat-only mismatch for {id}"
            );
        }
    }

    #[test]
    fn combat_category_only_relaxes_gain_healing_in_choices() {
        let state = crate::setup::create_solo_game(1, mk_types::enums::Hero::Braevalar);
        let ctx = CombatPlayabilityContext::from_state(&state, 0, CombatPhase::Block);
        let combat_cats = [CardCategory::Combat, CardCategory::Healing];
        let block = CardEffect::GainBlock {
            amount: 2,
            element: Element::Physical,
        };
        let heal = CardEffect::GainHealing { amount: 1 };

        // Choice with HealAllUnits / ReadyAllUnits stays rejected even with CardCategory::Combat.
        for unit_effect in [CardEffect::HealAllUnits, CardEffect::ReadyAllUnits] {
            let effect = CardEffect::Choice {
                options: vec![block.clone(), unit_effect],
            };
            assert!(
                ctx.is_card_effect_dominated(&effect, &combat_cats),
                "Choice containing HealAllUnits/ReadyAllUnits must stay forbidden in combat"
            );
        }

        // Compound with GainHealing stays rejected even with CardCategory::Combat.
        let compound = CardEffect::Compound {
            effects: vec![block, heal.clone()],
        };
        assert!(
            ctx.is_card_effect_dominated(&compound, &combat_cats),
            "Compound containing GainHealing must stay forbidden in combat"
        );

        // Top-level GainHealing stays rejected even with CardCategory::Combat.
        assert!(
            ctx.is_card_effect_dominated(&heal, &combat_cats),
            "Top-level GainHealing must stay forbidden in combat"
        );

        // Choice with GainHealing and Block IS allowed when CardCategory::Combat is present.
        let owtl = CardEffect::Choice {
            options: vec![
                CardEffect::GainMove { amount: 4 },
                heal,
                CardEffect::TerrainBasedBlock { bonus: 0 },
            ],
        };
        assert!(!ctx.is_card_effect_dominated(&owtl, &combat_cats));
        assert!(ctx.is_card_effect_dominated(&owtl, &[CardCategory::Healing]));
    }

    #[test]
    fn pending_option_domination_preserves_combat_category_choice_relaxation() {
        let state = crate::setup::create_solo_game(1, mk_types::enums::Hero::Braevalar);
        let block_ctx = CombatPlayabilityContext::from_state(&state, 0, CombatPhase::Block);
        let attack_ctx = CombatPlayabilityContext::from_state(&state, 0, CombatPhase::Attack);
        let ranged_ctx = CombatPlayabilityContext::from_state(&state, 0, CombatPhase::RangedSiege);

        let owtl_def = get_card(mk_data::cards::CARD_BRAEVALAR_ONE_WITH_THE_LAND).unwrap();
        let owtl_boosted = CardEffect::Choice {
            options: vec![
                CardEffect::GainMove { amount: 6 },
                CardEffect::GainHealing { amount: 2 },
                CardEffect::TerrainBasedBlock { bonus: 2 },
            ],
        };

        // BoostTarget carries One With The Land's powered_categories (includes Combat):
        // allowed in Block, still dominated in Attack and RangedSiege.
        assert!(!is_pending_option_dominated_with_categories(
            &owtl_boosted,
            owtl_def.powered_categories,
            false,
            false,
            Some(&block_ctx),
        ));
        assert!(is_pending_option_dominated_with_categories(
            &owtl_boosted,
            owtl_def.powered_categories,
            false,
            false,
            Some(&attack_ctx),
        ));
        assert!(is_pending_option_dominated_with_categories(
            &owtl_boosted,
            owtl_def.powered_categories,
            false,
            false,
            Some(&ranged_ctx),
        ));

        // Without CardCategory::Combat (e.g. Standard choices or Healing-only cards like
        // Tranquility / Rejuvenate), Choices containing GainHealing stay forbidden in combat.
        assert!(is_pending_option_dominated(
            &owtl_boosted,
            false,
            false,
            Some(&block_ctx),
        ));
        for healing_card_id in [
            mk_data::cards::CARD_TRANQUILITY,
            mk_data::cards::CARD_NOROWAS_REJUVENATE,
        ] {
            let def = get_card(healing_card_id).unwrap();
            assert!(
                is_pending_option_dominated_with_categories(
                    &def.powered_effect,
                    def.powered_categories,
                    false,
                    false,
                    Some(&block_ctx),
                ),
                "{healing_card_id} must remain dominated in combat"
            );
        }

        // An inner GainHealing branch is always dominated in combat, even with Combat category.
        let heal_leaf = CardEffect::GainHealing { amount: 2 };
        assert!(is_pending_option_dominated_with_categories(
            &heal_leaf,
            owtl_def.powered_categories,
            false,
            false,
            Some(&block_ctx),
        ));

        // Delegating to `is_card_effect_dominated` also keeps Attack-phase-only compounds
        // (e.g. `SelectCombatEnemy { defeat: true }` paired with Block) blocked outside Attack.
        let attack_phase_only_compound = CardEffect::Compound {
            effects: vec![
                CardEffect::GainBlock {
                    amount: 2,
                    element: Element::Physical,
                },
                CardEffect::SelectCombatEnemy {
                    template: SelectEnemyTemplate {
                        defeat: true,
                        ..SelectEnemyTemplate::new()
                    },
                },
            ],
        };
        assert!(is_pending_option_dominated_with_categories(
            &attack_phase_only_compound,
            &[CardCategory::Combat],
            false,
            false,
            Some(&block_ctx),
        ));
        assert!(is_pending_option_dominated_with_categories(
            &attack_phase_only_compound,
            &[CardCategory::Combat],
            false,
            false,
            Some(&ranged_ctx),
        ));
        assert!(!is_pending_option_dominated_with_categories(
            &attack_phase_only_compound,
            &[CardCategory::Combat],
            false,
            false,
            Some(&attack_ctx),
        ));

        // Outside combat: interaction-state pruning for Move vs Influence still applies.
        let move_opt = CardEffect::GainMove { amount: 6 };
        let inf_opt = CardEffect::GainInfluence { amount: 6 };
        assert!(is_pending_option_dominated_with_categories(
            &inf_opt,
            &[CardCategory::Influence],
            false,
            false,
            None,
        ));
        assert!(!is_pending_option_dominated_with_categories(
            &move_opt,
            &[CardCategory::Movement],
            false,
            false,
            None,
        ));
        assert!(is_pending_option_dominated_with_categories(
            &move_opt,
            &[CardCategory::Movement],
            true,
            false,
            None,
        ));
        assert!(!is_pending_option_dominated_with_categories(
            &inf_opt,
            &[CardCategory::Influence],
            true,
            false,
            None,
        ));
    }
}
