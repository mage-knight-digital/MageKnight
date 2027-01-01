//! Centralized modifier allocation, expiration, and typed scope queries.
//!
//! Distinguishes a modifier's **creator** (`created_by_player_id`), its **scope**
//! (`SelfScope`, `OtherPlayers`, `AllPlayers`, `OneUnit`, `AllUnits`, `OneEnemy`,
//! `AllEnemies`), and the **target** being queried (`Player`, `Unit`, `Enemy`).

use mk_types::enums::{CombatType, Element};
use mk_types::ids::{CombatInstanceId, ModifierId, PlayerId};
use mk_types::modifier::{
    ActiveModifier, CombatValueType, LeadershipBonusType, ModifierDuration, ModifierEffect,
    ModifierScope, ModifierSource, RuleOverride,
};
use mk_types::state::{ElementalValues, GameState};

/// Typed target for querying whether an [`ActiveModifier`] applies.
#[derive(Debug, Clone, Copy)]
pub enum ModifierTarget<'a> {
    /// Player-level rules, sideways values, terrain costs, mana overrides, hero damage reduction.
    Player(&'a PlayerId),
    /// Unit-level bonuses and resistances belonging to `owner_id`.
    Unit {
        owner_id: &'a PlayerId,
        unit_index: Option<usize>,
    },
    /// Enemy-level modifiers scoped to `enemy_instance_id`, optionally filtered to `acting_player_id`.
    Enemy {
        enemy_instance_id: &'a str,
        acting_player_id: Option<&'a PlayerId>,
    },
}

/// Allocate a unique monotonic [`ModifierId`] independent of `active_modifiers.len()`.
pub fn alloc_modifier_id(state: &mut GameState, prefix: &str) -> ModifierId {
    let seq = state.next_instance_counter;
    state.next_instance_counter += 1;
    ModifierId::from(format!("{prefix}_{seq}"))
}

/// Push an [`ActiveModifier`] with a freshly allocated monotonic [`ModifierId`].
pub fn push_modifier(
    state: &mut GameState,
    player_idx: usize,
    prefix: &str,
    source: ModifierSource,
    duration: ModifierDuration,
    scope: ModifierScope,
    effect: ModifierEffect,
) -> ModifierId {
    let id = alloc_modifier_id(state, prefix);
    let created_by_player_id = state.players[player_idx].id.clone();
    state.active_modifiers.push(ActiveModifier {
        id: id.clone(),
        source,
        duration,
        scope,
        effect,
        created_at_round: state.round,
        created_by_player_id,
    });
    id
}

/// Return true if `modifier` applies to `target` according to its scope and creator.
pub fn modifier_applies_to(modifier: &ActiveModifier, target: ModifierTarget<'_>) -> bool {
    match target {
        ModifierTarget::Player(player_id) => match &modifier.scope {
            ModifierScope::SelfScope => modifier.created_by_player_id == *player_id,
            ModifierScope::OtherPlayers => modifier.created_by_player_id != *player_id,
            ModifierScope::AllPlayers => true,
            ModifierScope::OneUnit { .. }
            | ModifierScope::AllUnits
            | ModifierScope::OneEnemy { .. }
            | ModifierScope::AllEnemies => false,
        },
        ModifierTarget::Unit {
            owner_id,
            unit_index,
        } => {
            if modifier.created_by_player_id != *owner_id {
                return false;
            }
            match &modifier.scope {
                ModifierScope::AllUnits => true,
                ModifierScope::OneUnit { unit_index: idx } => {
                    unit_index.is_some_and(|i| *idx as usize == i)
                }
                ModifierScope::SelfScope
                | ModifierScope::OtherPlayers
                | ModifierScope::AllPlayers
                | ModifierScope::OneEnemy { .. }
                | ModifierScope::AllEnemies => false,
            }
        }
        ModifierTarget::Enemy {
            enemy_instance_id,
            acting_player_id,
        } => {
            if acting_player_id.is_some_and(|pid| modifier.created_by_player_id != *pid) {
                return false;
            }
            match &modifier.scope {
                ModifierScope::OneEnemy { enemy_id } => enemy_id == enemy_instance_id,
                ModifierScope::AllEnemies => true,
                ModifierScope::SelfScope
                | ModifierScope::OtherPlayers
                | ModifierScope::AllPlayers
                | ModifierScope::OneUnit { .. }
                | ModifierScope::AllUnits => false,
            }
        }
    }
}

/// Check whether `modifier` applies to `player_id`.
pub fn modifier_applies_to_player(modifier: &ActiveModifier, player_id: &PlayerId) -> bool {
    modifier_applies_to(modifier, ModifierTarget::Player(player_id))
}

/// Check whether `modifier` applies to a unit owned by `owner_id` at `unit_index`.
pub fn modifier_applies_to_unit(
    modifier: &ActiveModifier,
    owner_id: &PlayerId,
    unit_index: Option<usize>,
) -> bool {
    modifier_applies_to(
        modifier,
        ModifierTarget::Unit {
            owner_id,
            unit_index,
        },
    )
}

/// Check whether `modifier` applies to `enemy_instance_id` (optionally scoped to `acting_player_id`).
pub fn modifier_applies_to_enemy(
    modifier: &ActiveModifier,
    enemy_instance_id: &str,
    acting_player_id: Option<&PlayerId>,
) -> bool {
    modifier_applies_to(
        modifier,
        ModifierTarget::Enemy {
            enemy_instance_id,
            acting_player_id,
        },
    )
}

/// Iterate over modifiers applicable to `target`.
pub fn modifiers_for<'a>(
    modifiers: &'a [ActiveModifier],
    target: ModifierTarget<'a>,
) -> impl Iterator<Item = &'a ActiveModifier> + 'a {
    modifiers
        .iter()
        .filter(move |modifier| modifier_applies_to(modifier, target))
}

/// Return true if `modifier` applies to `target` within `state`.
///
/// In 2v2 Team Game mode (`teams_enabled`), `ModifierScope::OtherPlayers` modifiers
/// created by a Skill ignore teammates, while Spell/Card modifiers still affect them
/// (*"Magic does not recognize friend from foe"*, rulebook p. 14).
pub fn modifier_applies_to_in_state(
    state: &GameState,
    modifier: &ActiveModifier,
    target: ModifierTarget<'_>,
) -> bool {
    if !modifier_applies_to(modifier, target) {
        return false;
    }
    if let ModifierTarget::Player(player_id) = target {
        if matches!(modifier.scope, ModifierScope::OtherPlayers)
            && matches!(modifier.source, ModifierSource::Skill { .. })
            && crate::teams::are_teammates(state, &modifier.created_by_player_id, player_id)
        {
            return false;
        }
    }
    true
}

/// Iterate over modifiers applicable to `target` within `state`.
pub fn modifiers_for_in_state<'a>(
    state: &'a GameState,
    target: ModifierTarget<'a>,
) -> impl Iterator<Item = &'a ActiveModifier> + 'a {
    state
        .active_modifiers
        .iter()
        .filter(move |modifier| modifier_applies_to_in_state(state, modifier, target))
}

/// Iterate over modifiers created by `creator_id`.
pub fn modifiers_created_by<'a>(
    modifiers: &'a [ActiveModifier],
    creator_id: &'a PlayerId,
) -> impl Iterator<Item = &'a ActiveModifier> + 'a {
    modifiers
        .iter()
        .filter(move |modifier| modifier.created_by_player_id == *creator_id)
}

/// Check if a rule override is active for `player_idx`.
pub fn is_rule_active(state: &GameState, player_idx: usize, rule: RuleOverride) -> bool {
    let player_id = &state.players[player_idx].id;
    modifiers_for_in_state(state, ModifierTarget::Player(player_id)).any(|m| {
        matches!(&m.effect, ModifierEffect::RuleOverride { rule: r } if *r == rule)
    })
}

/// Keep `OneUnit` modifier indices aligned when a unit is destroyed/removed.
pub fn reindex_unit_modifiers_on_destroy(
    modifiers: &mut Vec<ActiveModifier>,
    owner_id: &PlayerId,
    destroyed_unit_idx: usize,
) {
    modifiers.retain_mut(|m| {
        if m.created_by_player_id == *owner_id {
            if let ModifierScope::OneUnit { ref mut unit_index } = m.scope {
                let idx = *unit_index as usize;
                if idx == destroyed_unit_idx {
                    return false;
                }
                if idx > destroyed_unit_idx {
                    *unit_index -= 1;
                }
            }
        }
        true
    });
}

/// Expire all modifiers with `Combat` duration.
pub fn expire_modifiers_combat(modifiers: &mut Vec<ActiveModifier>) {
    modifiers.retain(|m| m.duration != ModifierDuration::Combat);
}

fn clear_mana_curse_trigger(modifier: &mut ActiveModifier, player_id: &PlayerId) {
    if let ModifierEffect::ManaCurse {
        wounded_player_ids_this_turn,
        ..
    } = &mut modifier.effect
    {
        wounded_player_ids_this_turn.retain(|pid| pid != player_id);
    }
}

/// Expire `Turn` duration modifiers created by the given player, and clear
/// per-turn `ManaCurse` trigger tracking for `player_id`.
pub fn expire_modifiers_turn_end(modifiers: &mut Vec<ActiveModifier>, player_id: &PlayerId) {
    modifiers.retain_mut(|m| {
        if m.duration == ModifierDuration::Turn && m.created_by_player_id == *player_id {
            return false;
        }
        clear_mana_curse_trigger(m, player_id);
        true
    });
}

/// Expire `UntilNextTurn` modifiers created by the given player (at their turn start),
/// and clear per-turn `ManaCurse` trigger tracking for `player_id`.
pub fn expire_modifiers_turn_start(modifiers: &mut Vec<ActiveModifier>, player_id: &PlayerId) {
    modifiers.retain_mut(|m| {
        if m.duration == ModifierDuration::UntilNextTurn && m.created_by_player_id == *player_id {
            return false;
        }
        clear_mana_curse_trigger(m, player_id);
        true
    });
}

/// Expire all modifiers with `Round` duration.
pub fn expire_modifiers_round_end(modifiers: &mut Vec<ActiveModifier>) {
    modifiers.retain(|m| m.duration != ModifierDuration::Round);
}

/// Best (lowest) non-zero move-to-attack conversion rate for `attack_type`,
/// optionally constrained to rates dividing `spend`.
pub fn effective_move_to_attack_cost(
    modifiers: &[ActiveModifier],
    player_id: &PlayerId,
    attack_type: CombatValueType,
    spend: Option<u32>,
) -> Option<u32> {
    modifiers_for(modifiers, ModifierTarget::Player(player_id))
        .filter_map(|m| match &m.effect {
            ModifierEffect::MoveToAttackConversion {
                cost_per_point,
                attack_type: at,
            } if *at == attack_type
                && *cost_per_point > 0
                && spend.is_none_or(|points| points > 0 && points.is_multiple_of(*cost_per_point)) =>
            {
                Some(*cost_per_point)
            }
            _ => None,
        })
        .min()
}

/// Best (lowest) non-zero influence-to-block conversion rate for `element`,
/// optionally constrained to rates dividing `spend`.
pub fn effective_influence_to_block_cost(
    modifiers: &[ActiveModifier],
    player_id: &PlayerId,
    element: Option<Element>,
    spend: Option<u32>,
) -> Option<u32> {
    modifiers_for(modifiers, ModifierTarget::Player(player_id))
        .filter_map(|m| match &m.effect {
            ModifierEffect::InfluenceToBlockConversion {
                cost_per_point,
                element: el,
            } if *el == element
                && *cost_per_point > 0
                && spend.is_none_or(|points| points > 0 && points.is_multiple_of(*cost_per_point)) =>
            {
                Some(*cost_per_point)
            }
            _ => None,
        })
        .min()
}

/// Consume and return the first queued `LeadershipBonus` matching `kind` for `player_idx`,
/// or `0` if none is active.
pub(crate) fn consume_leadership_bonus(
    state: &mut GameState,
    player_idx: usize,
    kind: LeadershipBonusType,
) -> i32 {
    let player_id = &state.players[player_idx].id;
    let found = state
        .active_modifiers
        .iter()
        .enumerate()
        .find_map(|(idx, m)| match &m.effect {
            ModifierEffect::LeadershipBonus { bonus_type, amount }
                if *bonus_type == kind && modifier_applies_to_player(m, player_id) =>
            {
                Some((idx, *amount))
            }
            _ => None,
        });
    match found {
        Some((idx, bonus)) => {
            state.active_modifiers.remove(idx);
            bonus
        }
        None => 0,
    }
}

pub(crate) fn possess_restricted_elements(
    attack_amount: u32,
    element: Element,
    elements: Option<ElementalValues>,
) -> ElementalValues {
    if let Some(ev) = elements {
        ev
    } else {
        let mut ev = ElementalValues::default();
        crate::combat::add_to_elemental(&mut ev, element, attack_amount);
        ev
    }
}

/// Sum `(normal, siege)` attack elements granted by *Possess* restrictions that
/// cannot be spent against `targets`. When `also_siege` is true (`AddSiegeToAttacks`
/// routed the attack directly to `siege`), only the `siege` pool is excluded.
pub(crate) fn possess_excluded_elements(
    modifiers: &[ActiveModifier],
    player_id: &PlayerId,
    targets: &[CombatInstanceId],
) -> (ElementalValues, ElementalValues) {
    let mut excluded_normal = ElementalValues::default();
    let mut excluded_siege = ElementalValues::default();
    for modifier in modifiers_for(modifiers, ModifierTarget::Player(player_id)) {
        if let ModifierEffect::PossessAttackRestriction {
            possessed_enemy_id,
            attack_amount,
            element,
            elements,
            also_siege,
        } = &modifier.effect
        {
            if targets
                .iter()
                .any(|id| id.as_str() == possessed_enemy_id.as_str())
            {
                let restricted =
                    possess_restricted_elements(*attack_amount, *element, *elements);
                if *also_siege {
                    excluded_siege =
                        crate::combat_resolution::add_elements(&excluded_siege, &restricted);
                } else {
                    excluded_normal =
                        crate::combat_resolution::add_elements(&excluded_normal, &restricted);
                }
            }
        }
    }
    (excluded_normal, excluded_siege)
}

/// Consume *Possess* restrictions whose restricted pool was spent against targets
/// that excluded the possessed enemy.
pub(crate) fn consume_possess_attack_restrictions(
    modifiers: &mut Vec<ActiveModifier>,
    player_id: &PlayerId,
    targets: &[CombatInstanceId],
    in_ranged_siege: bool,
    attack_type: CombatType,
) {
    modifiers.retain(|modifier| {
        if !modifier_applies_to_player(modifier, player_id) {
            return true;
        }
        let ModifierEffect::PossessAttackRestriction {
            possessed_enemy_id,
            also_siege,
            ..
        } = &modifier.effect
        else {
            return true;
        };
        if targets
            .iter()
            .any(|id| id.as_str() == possessed_enemy_id.as_str())
        {
            return true;
        }
        if in_ranged_siege {
            !*also_siege
        } else {
            attack_type != CombatType::Melee
        }
    });
}

/// Find the lowest-cost active `LearningDiscount` modifier applying to `player_idx`
/// for `destination`, optionally capped by `max_cost`.
pub fn find_learning_discount_modifier(
    state: &GameState,
    player_idx: usize,
    destination: mk_types::modifier::LearningDestination,
    max_cost: Option<u32>,
) -> Option<(ModifierId, u32)> {
    let player_id = &state.players[player_idx].id;
    state
        .active_modifiers
        .iter()
        .filter_map(|m| match m.effect {
            ModifierEffect::LearningDiscount {
                cost,
                destination: mod_dest,
            } if mod_dest == destination
                && modifier_applies_to_player(m, player_id)
                && max_cost.is_none_or(|cap| cost <= cap) =>
            {
                Some((m.id.clone(), cost))
            }
            _ => None,
        })
        .min_by_key(|(_, cost)| *cost)
}

#[cfg(test)]
mod tests {
    use super::*;
    use mk_data::cards::CARD_MARCH;
    use crate::setup::create_two_player_game;
    use mk_types::enums::Hero;
    use mk_types::ids::CardId;

    fn sample_modifier(
        id: &str,
        creator: &PlayerId,
        duration: ModifierDuration,
        scope: ModifierScope,
    ) -> ActiveModifier {
        ActiveModifier {
            id: ModifierId::from(id),
            source: ModifierSource::Card {
                card_id: CardId::from(CARD_MARCH),
                player_id: creator.clone(),
            },
            duration,
            scope,
            effect: ModifierEffect::RuleOverride {
                rule: RuleOverride::WoundsPlayableSideways,
            },
            created_at_round: 1,
            created_by_player_id: creator.clone(),
        }
    }

    #[test]
    fn alloc_modifier_id_is_monotonic_across_removals() {
        let mut state = create_two_player_game(42, Hero::Arythea, Hero::Tovak);
        let pid = state.players[0].id.clone();
        let id1 = push_modifier(
            &mut state,
            0,
            "mod",
            ModifierSource::Card {
                card_id: CardId::from(CARD_MARCH),
                player_id: pid.clone(),
            },
            ModifierDuration::Combat,
            ModifierScope::SelfScope,
            ModifierEffect::RemoveResistances,
        );
        let id2 = push_modifier(
            &mut state,
            0,
            "mod",
            ModifierSource::Card {
                card_id: CardId::from(CARD_MARCH),
                player_id: pid.clone(),
            },
            ModifierDuration::Combat,
            ModifierScope::SelfScope,
            ModifierEffect::RemoveResistances,
        );
        state.active_modifiers.remove(0);
        let id3 = push_modifier(
            &mut state,
            0,
            "mod",
            ModifierSource::Card {
                card_id: CardId::from(CARD_MARCH),
                player_id: pid,
            },
            ModifierDuration::Combat,
            ModifierScope::SelfScope,
            ModifierEffect::RemoveResistances,
        );
        assert_ne!(id1, id2);
        assert_ne!(id2, id3);
        assert_ne!(id1, id3);
    }

    #[test]
    fn player_target_respects_scope_and_rejects_unit_or_enemy_scopes() {
        let p0 = PlayerId::from("player_0");
        let p1 = PlayerId::from("player_1");

        let self_mod = sample_modifier("m1", &p0, ModifierDuration::Turn, ModifierScope::SelfScope);
        let other_mod =
            sample_modifier("m2", &p0, ModifierDuration::Round, ModifierScope::OtherPlayers);
        let all_mod =
            sample_modifier("m3", &p0, ModifierDuration::Round, ModifierScope::AllPlayers);
        let enemy_mod = sample_modifier(
            "m4",
            &p0,
            ModifierDuration::Combat,
            ModifierScope::OneEnemy {
                enemy_id: "enemy_0".to_string(),
            },
        );
        let unit_mod = sample_modifier(
            "m5",
            &p0,
            ModifierDuration::Combat,
            ModifierScope::OneUnit { unit_index: 0 },
        );

        assert!(modifier_applies_to_player(&self_mod, &p0));
        assert!(!modifier_applies_to_player(&self_mod, &p1));

        assert!(!modifier_applies_to_player(&other_mod, &p0));
        assert!(modifier_applies_to_player(&other_mod, &p1));

        assert!(modifier_applies_to_player(&all_mod, &p0));
        assert!(modifier_applies_to_player(&all_mod, &p1));

        assert!(!modifier_applies_to_player(&enemy_mod, &p0));
        assert!(!modifier_applies_to_player(&unit_mod, &p0));
    }

    #[test]
    fn unit_target_and_reindex_on_destroy() {
        let p0 = PlayerId::from("player_0");
        let p1 = PlayerId::from("player_1");

        let mut mods = vec![
            sample_modifier("u0", &p0, ModifierDuration::Combat, ModifierScope::OneUnit { unit_index: 0 }),
            sample_modifier("u1", &p0, ModifierDuration::Combat, ModifierScope::OneUnit { unit_index: 1 }),
            sample_modifier("u2", &p0, ModifierDuration::Combat, ModifierScope::OneUnit { unit_index: 2 }),
            sample_modifier("uall", &p0, ModifierDuration::Combat, ModifierScope::AllUnits),
            sample_modifier("p1_u1", &p1, ModifierDuration::Combat, ModifierScope::OneUnit { unit_index: 1 }),
        ];

        assert!(modifier_applies_to_unit(&mods[1], &p0, Some(1)));
        assert!(!modifier_applies_to_unit(&mods[1], &p0, Some(0)));
        assert!(!modifier_applies_to_unit(&mods[1], &p1, Some(1)));
        assert!(modifier_applies_to_unit(&mods[3], &p0, Some(2)));
        assert!(!modifier_applies_to_unit(&mods[3], &p1, Some(0)));

        reindex_unit_modifiers_on_destroy(&mut mods, &p0, 1);
        assert_eq!(mods.len(), 4);
        assert!(mods.iter().all(|m| m.id.as_str() != "u1"));
        // u2 should shift from 2 -> 1
        assert!(matches!(mods[1].scope, ModifierScope::OneUnit { unit_index: 1 }));
        // p1_u1 must remain untouched
        assert!(matches!(mods[3].scope, ModifierScope::OneUnit { unit_index: 1 }));
    }

    #[test]
    fn enemy_target_filters_by_acting_player() {
        let p0 = PlayerId::from("player_0");
        let p1 = PlayerId::from("player_1");
        let all_enemies =
            sample_modifier("e_all", &p0, ModifierDuration::Combat, ModifierScope::AllEnemies);
        let one_enemy = sample_modifier(
            "e_one",
            &p0,
            ModifierDuration::Combat,
            ModifierScope::OneEnemy {
                enemy_id: "enemy_0".to_string(),
            },
        );

        assert!(modifier_applies_to_enemy(&all_enemies, "enemy_1", Some(&p0)));
        assert!(!modifier_applies_to_enemy(&all_enemies, "enemy_1", Some(&p1)));
        assert!(modifier_applies_to_enemy(&all_enemies, "enemy_1", None));

        assert!(modifier_applies_to_enemy(&one_enemy, "enemy_0", Some(&p0)));
        assert!(!modifier_applies_to_enemy(&one_enemy, "enemy_1", Some(&p0)));
        assert!(!modifier_applies_to_enemy(&one_enemy, "enemy_0", Some(&p1)));
    }

    #[test]
    fn consume_leadership_bonus_is_player_and_kind_scoped() {
        let mut state = create_two_player_game(42, Hero::Norowas, Hero::Tovak);
        let p0 = state.players[0].id.clone();
        push_modifier(
            &mut state,
            0,
            "mod",
            ModifierSource::Skill {
                skill_id: mk_types::ids::SkillId::from(mk_data::skills::SKILL_NOROWAS_LEADERSHIP),
                player_id: p0,
            },
            ModifierDuration::Turn,
            ModifierScope::SelfScope,
            ModifierEffect::LeadershipBonus {
                bonus_type: LeadershipBonusType::Block,
                amount: 3,
            },
        );

        // Wrong player and wrong kind leave the modifier queued.
        assert_eq!(consume_leadership_bonus(&mut state, 1, LeadershipBonusType::Block), 0);
        assert_eq!(consume_leadership_bonus(&mut state, 0, LeadershipBonusType::Attack), 0);
        assert_eq!(state.active_modifiers.len(), 1);

        // Matching player and kind consumes once and returns the amount.
        assert_eq!(consume_leadership_bonus(&mut state, 0, LeadershipBonusType::Block), 3);
        assert!(state.active_modifiers.is_empty());
        assert_eq!(consume_leadership_bonus(&mut state, 0, LeadershipBonusType::Block), 0);
    }
}
