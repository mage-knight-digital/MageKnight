//! Pure functions for elemental math and combat resolution.
//!
//! All functions are stateless — they compute results from enemy definitions,
//! accumulated values, and combat phase. No GameState mutation happens here.

use std::collections::BTreeMap;

use mk_data::cards::{
    CARD_BANNER_OF_FORTITUDE, CARD_BANNER_OF_GLORY, CARD_BANNER_OF_PROTECTION,
};
use mk_data::enemies::{attack_count, get_enemy, EnemyDefinition};
use mk_data::units::UnitDefinition;
use mk_data::volkare_attack::get_volkare_attack_def;
use mk_types::enums::*;
use mk_types::ids::{CombatInstanceId, ModifierId, PlayerId, UnitInstanceId};
use mk_types::state::{
    AccumulatedAttack, BannerAttachment, CombatAccumulator, CombatEnemy, CombatEnemyOrigin,
    CombatState, ElementalValues, FactionLeaderState, GameState, PlayerFlags, PlayerState, PlayerUnit,
    VOLKARE_COMBAT_INSTANCE_ID,
};

/// Resolve the static [`EnemyDefinition`] for any combat participant.
///
/// Leaders use their combat-start level and Volkare uses his rolled die face.
pub fn enemy_definition(enemy: &CombatEnemy) -> Option<&'static EnemyDefinition> {
    enemy_definition_for_origin(&enemy.origin, enemy.enemy_id.as_str())
}

/// Shared by entry validation and live combat, before and after instance IDs exist.
pub(crate) fn enemy_definition_for_origin(
    origin: &CombatEnemyOrigin,
    id: &str,
) -> Option<&'static EnemyDefinition> {
    match origin {
        CombatEnemyOrigin::VolkarePersonal { die_color } => Some(get_volkare_attack_def(*die_color)),
        CombatEnemyOrigin::FactionLeader { faction, level, .. } => {
            mk_data::faction_leaders::get_faction_leader_enemy_def(id, *level)
                .filter(|def| def.faction == Some(*faction))
        }
        _ => get_enemy(id),
    }
}

/// Returns true if `enemy` can be targeted or altered by player attacks, skills, spells,
/// banners, or combat modifiers. General Volkare's personal attack is untargetable and
/// immune to all player effects (blockable only).
pub fn is_targetable_by_player_effects(enemy: &CombatEnemy) -> bool {
    !enemy.is_volkare()
}

// =============================================================================
// Elemental attack math
// =============================================================================

/// Check if an attack element is resisted by the given resistance set.
///
/// - Physical ← Physical resistance
/// - Fire ← Fire resistance
/// - Ice ← Ice resistance
/// - ColdFire ← BOTH Fire AND Ice resistance present
pub fn is_attack_resisted(element: Element, resistances: &[ResistanceElement]) -> bool {
    match element {
        Element::Physical => resistances.contains(&ResistanceElement::Physical),
        Element::Fire => resistances.contains(&ResistanceElement::Fire),
        Element::Ice => resistances.contains(&ResistanceElement::Ice),
        Element::ColdFire => {
            resistances.contains(&ResistanceElement::Fire)
                && resistances.contains(&ResistanceElement::Ice)
        }
    }
}

/// Calculate effective attack value after resistance halving.
///
/// Each elemental component is checked against the combined resistance set.
/// The resisted subtotal is halved, rounding down.
pub fn calculate_effective_attack(
    attack_elements: &ElementalValues,
    resistances: &[ResistanceElement],
) -> u32 {
    effective_attack_against_group(
        attack_elements,
        resistances,
        is_attack_resisted(Element::ColdFire, resistances),
    )
}

fn effective_attack_against_group(
    attack: &ElementalValues,
    resistances: &[ResistanceElement],
    cold_fire_resisted: bool,
) -> u32 {
    let (efficient, inefficient) = [
        (
            attack.physical,
            resistances.contains(&ResistanceElement::Physical),
        ),
        (attack.fire, resistances.contains(&ResistanceElement::Fire)),
        (attack.ice, resistances.contains(&ResistanceElement::Ice)),
        (attack.cold_fire, cold_fire_resisted),
    ]
    .into_iter()
    .fold((0, 0), |(efficient, inefficient), (value, resisted)| {
        if resisted {
            (efficient, inefficient + value)
        } else {
            (efficient + value, inefficient)
        }
    });
    efficient + inefficient / 2
}

/// Combine resistances from all target enemies (union).
/// If ANY enemy resists an element, it applies to the whole group.
pub fn combine_resistances(enemy_defs: &[&EnemyDefinition]) -> Vec<ResistanceElement> {
    let mut combined = Vec::new();
    for def in enemy_defs {
        for &res in def.resistances {
            if !combined.contains(&res) {
                combined.push(res);
            }
        }
    }
    combined
}

// =============================================================================
// Block efficiency math
// =============================================================================

/// Check if a block element is efficient against an attack element.
///
/// | Attack     | Efficient Block            |
/// |-----------|----------------------------|
/// | Physical  | Physical, Fire, Ice, ColdFire |
/// | Fire      | Ice, ColdFire              |
/// | Ice       | Fire, ColdFire             |
/// | ColdFire  | ColdFire only              |
pub fn is_block_efficient(block_element: Element, attack_element: Element) -> bool {
    match attack_element {
        Element::Physical => true, // All block types efficient vs physical
        Element::Fire => matches!(block_element, Element::Ice | Element::ColdFire),
        Element::Ice => matches!(block_element, Element::Fire | Element::ColdFire),
        Element::ColdFire => matches!(block_element, Element::ColdFire),
    }
}

/// Calculate effective block value against an attack element.
///
/// efficient_total + floor(inefficient_total / 2)
pub fn calculate_effective_block(
    block_elements: &ElementalValues,
    attack_element: Element,
) -> u32 {
    let mut attack_elements = ElementalValues::default();
    crate::combat::add_to_elemental(&mut attack_elements, attack_element, 1);
    calculate_effective_pvp_block(block_elements, &attack_elements)
}

/// Whether `block_element` is efficient against at least one non-zero element
/// present in `attack_elements` (rulebook p. 11 multi-element PvP rule).
pub fn is_block_efficient_against_elements(
    block_element: Element,
    attack_elements: &ElementalValues,
) -> bool {
    (attack_elements.physical > 0 && is_block_efficient(block_element, Element::Physical))
        || (attack_elements.fire > 0 && is_block_efficient(block_element, Element::Fire))
        || (attack_elements.ice > 0 && is_block_efficient(block_element, Element::Ice))
        || (attack_elements.cold_fire > 0 && is_block_efficient(block_element, Element::ColdFire))
}

/// Calculate effective PvP block value against a multi-element attack:
/// `efficient_total + floor(inefficient_total / 2)`.
pub fn calculate_effective_pvp_block(
    block_elements: &ElementalValues,
    attack_elements: &ElementalValues,
) -> u32 {
    let mut efficient = 0u32;
    let mut inefficient = 0u32;

    for (element, value) in [
        (Element::Physical, block_elements.physical),
        (Element::Fire, block_elements.fire),
        (Element::Ice, block_elements.ice),
        (Element::ColdFire, block_elements.cold_fire),
    ] {
        if is_block_efficient_against_elements(element, attack_elements) {
            efficient += value;
        } else {
            inefficient += value;
        }
    }

    efficient + inefficient / 2
}

// =============================================================================
// Enemy queries
// =============================================================================

/// Get the effective armor for an enemy in the given combat phase.
///
/// Elusive enemies have two armor values. The higher (`armor_elusive`) is used
/// in Ranged/Siege and in the Attack phase when NOT all attacks were blocked.
/// The lower (`armor`) is used in the Attack phase only when ALL attacks were
/// successfully blocked.
pub fn get_enemy_armor_for_phase(def: &EnemyDefinition, phase: CombatPhase, is_blocked: bool) -> u32 {
    if let Some(elusive_armor) = def.armor_elusive {
        // Attack phase with all attacks blocked → use lower armor
        if phase == CombatPhase::Attack && is_blocked {
            return def.armor;
        }
        // All other phases (Ranged/Siege) or Attack without full block → higher armor
        return elusive_armor;
    }
    def.armor
}

/// Check if an enemy has a specific ability.
pub fn has_ability(def: &EnemyDefinition, ability: EnemyAbilityType) -> bool {
    def.abilities.contains(&ability)
}

/// Check if an enemy is a summoner (top-level `Summon`/`SummonGreen` or
/// multi-attack whose attacks are all `Summon`/`SummonGreen`, e.g., `Dragon Summoner`).
pub fn is_summoner(def: &EnemyDefinition) -> bool {
    has_ability(def, EnemyAbilityType::Summon)
        || has_ability(def, EnemyAbilityType::SummonGreen)
        || def.attacks.is_some_and(|attacks| {
            // An empty list denotes a leader whose summons replace all personal attacks.
            attacks.iter().all(|a| {
                matches!(
                    a.ability,
                    Some(EnemyAbilityType::Summon | EnemyAbilityType::SummonGreen)
                )
            })
        })
}

/// Get total effective armor including phase, vampiric, and defend bonuses.
pub fn get_effective_armor(
    def: &EnemyDefinition,
    phase: CombatPhase,
    vampiric_bonus: u32,
    defend_bonus: u32,
    is_blocked: bool,
) -> u32 {
    get_enemy_armor_for_phase(def, phase, is_blocked) + vampiric_bonus + defend_bonus
}

/// Get attack info for a specific attack index.
///
/// Returns `(damage, element, is_swift)`.
/// For single-attack enemies, use attack_index=0.
/// For multi-attack, uses the `attacks` array.
pub fn get_enemy_attack_info(
    def: &EnemyDefinition,
    attack_index: usize,
) -> (u32, Element, bool) {
    let is_swift = has_ability(def, EnemyAbilityType::Swift);

    if let Some(attacks) = def.attacks {
        if attack_index < attacks.len() {
            let atk = &attacks[attack_index];
            let atk_swift = is_swift || atk.ability == Some(EnemyAbilityType::Swift);
            return (atk.damage, atk.element, atk_swift);
        }
    }

    // Single-attack enemy (attack_index=0)
    (def.attack, def.attack_element, is_swift)
}

// =============================================================================
// City defender bonuses
// =============================================================================
//
// Per rulebook + FAQ:
// - White city: all defenders get +1 Armor
// - Blue city: +2 Attack if Ice or Fire attack, +1 Attack if ColdFire attack
// - Red city: defenders with physical attack gain Brutal
// - Green city: defenders with physical attack gain Poison
//
// These bonuses cannot be removed by Know Your Prey (they're location-based).
//
// FAQ S4: Only enemies *inside* the city get the bonus. Provoked rampaging
// enemies from adjacent hexes do NOT get the city bonus. Summoned monsters
// from city defenders DO get the bonus.

/// Determine the effective city colors for a specific enemy (up to 2 for a Megapolis).
///
/// Returns `[combat.city_color, combat.secondary_city_color]` if the enemy is a city
/// defender (`is_required_for_conquest`) or was summoned by a city defender.
/// Provoked rampaging enemies (not required for conquest) return `[None, None]`.
pub fn effective_city_colors_for_enemy(
    combat: &CombatState,
    enemy: &CombatEnemy,
) -> [Option<BasicManaColor>; 2] {
    if combat.city_color.is_none() && combat.secondary_city_color.is_none() {
        return [None, None];
    }

    if enemy.is_required_for_conquest {
        return [combat.city_color, combat.secondary_city_color];
    }

    // Summoned by a city defender? Check the summoner's is_required_for_conquest.
    if let Some(ref summoner_id) = enemy.summoned_by_instance_id {
        if let Some(summoner) = combat.enemies.iter().find(|e| e.instance_id == *summoner_id) {
            if summoner.is_required_for_conquest {
                return [combat.city_color, combat.secondary_city_color];
            }
        }
    }

    [None, None]
}

/// Determine the effective primary city color for a specific enemy.
pub fn effective_city_color_for_enemy(
    combat: &CombatState,
    enemy: &CombatEnemy,
) -> Option<BasicManaColor> {
    effective_city_colors_for_enemy(combat, enemy)[0]
}

/// Get the city armor bonus across one or two city colors (White: +1 armor).
pub fn city_armor_bonus_multi(city_colors: [Option<BasicManaColor>; 2]) -> u32 {
    u32::from(city_colors.contains(&Some(BasicManaColor::White)))
}

/// Get the city armor bonus for an enemy at a city.
/// White city: +1 armor for all defenders.
pub fn city_armor_bonus(city_color: Option<BasicManaColor>) -> u32 {
    city_armor_bonus_multi([city_color, None])
}

/// Get the city attack bonus across one or two city colors (Blue: +2 Fire/Ice, +1 ColdFire).
pub fn city_attack_bonus_multi(city_colors: [Option<BasicManaColor>; 2], element: Element) -> u32 {
    if city_colors.contains(&Some(BasicManaColor::Blue)) {
        match element {
            Element::Ice | Element::Fire => 2,
            Element::ColdFire => 1,
            Element::Physical => 0,
        }
    } else {
        0
    }
}

/// Get the city attack bonus for a specific attack element.
/// Blue city: +2 for Ice or Fire, +1 for ColdFire.
pub fn city_attack_bonus(city_color: Option<BasicManaColor>, element: Element) -> u32 {
    city_attack_bonus_multi([city_color, None], element)
}

/// Check if an enemy has a specific ability, including abilities granted by one or two cities.
/// Red city: physical attackers gain Brutal.
/// Green city: physical attackers gain Poison.
pub fn has_ability_with_cities(
    def: &EnemyDefinition,
    ability: EnemyAbilityType,
    city_colors: [Option<BasicManaColor>; 2],
) -> bool {
    if def.abilities.contains(&ability) {
        return true;
    }
    if def.attack_element == Element::Physical {
        return city_colors.into_iter().any(|city_color| {
            matches!(
                (city_color, ability),
                (Some(BasicManaColor::Red), EnemyAbilityType::Brutal)
                    | (Some(BasicManaColor::Green), EnemyAbilityType::Poison)
            )
        });
    }
    false
}

/// Check if an enemy has a specific ability, including city-granted abilities.
/// Red city: physical attackers gain Brutal.
/// Green city: physical attackers gain Poison.
pub fn has_ability_with_city(
    def: &EnemyDefinition,
    ability: EnemyAbilityType,
    city_color: Option<BasicManaColor>,
) -> bool {
    has_ability_with_cities(def, ability, [city_color, None])
}

/// Get effective armor with city bonus.
pub fn get_effective_armor_with_city(
    def: &EnemyDefinition,
    phase: CombatPhase,
    vampiric_bonus: u32,
    defend_bonus: u32,
    city_color: Option<BasicManaColor>,
    is_blocked: bool,
) -> u32 {
    get_effective_armor(def, phase, vampiric_bonus, defend_bonus, is_blocked) + city_armor_bonus(city_color)
}

/// Get attack info with city bonuses applied across one or two city colors.
///
/// Returns `(damage, element, is_swift)` with Blue city bonus added.
pub fn get_enemy_attack_info_with_cities(
    def: &EnemyDefinition,
    attack_index: usize,
    city_colors: [Option<BasicManaColor>; 2],
) -> (u32, Element, bool) {
    let (damage, element, is_swift) = get_enemy_attack_info(def, attack_index);
    let bonus = city_attack_bonus_multi(city_colors, element);
    (damage + bonus, element, is_swift)
}

/// Get attack info with city bonus applied to damage.
///
/// Returns `(damage, element, is_swift)` with Blue city bonus added.
pub fn get_enemy_attack_info_with_city(
    def: &EnemyDefinition,
    attack_index: usize,
    city_color: Option<BasicManaColor>,
) -> (u32, Element, bool) {
    get_enemy_attack_info_with_cities(def, attack_index, [city_color, None])
}

/// Shared hero wound math for an attack damage value with optional city Brutal/Poison bonuses.
fn hero_wounds_for_damage(
    enemy_def: &EnemyDefinition,
    hero_armor: u32,
    damage: u32,
    city_colors: [Option<BasicManaColor>; 2],
) -> (u32, bool) {
    if damage == 0 || hero_armor == 0 {
        return (0, false);
    }
    let is_brutal = has_ability_with_cities(enemy_def, EnemyAbilityType::Brutal, city_colors);
    let effective_damage = if is_brutal { damage * 2 } else { damage };
    let is_poison = has_ability_with_cities(enemy_def, EnemyAbilityType::Poison, city_colors);
    let wounds = effective_damage.div_ceil(hero_armor);
    (wounds, is_poison)
}

/// Calculate hero wounds with city bonuses (Brutal/Poison from Red/Green city).
pub fn calculate_hero_wounds_with_city(
    enemy_def: &EnemyDefinition,
    attack_index: usize,
    hero_armor: u32,
    city_color: Option<BasicManaColor>,
) -> (u32, bool) {
    let (damage, _element, _is_swift) =
        get_enemy_attack_info_with_city(enemy_def, attack_index, city_color);
    hero_wounds_for_damage(enemy_def, hero_armor, damage, [city_color, None])
}

/// Calculate hero wounds from pre-computed damage with city bonuses.
pub fn calculate_hero_wounds_with_damage_and_city(
    enemy_def: &EnemyDefinition,
    _attack_index: usize,
    hero_armor: u32,
    damage: u32,
    city_color: Option<BasicManaColor>,
) -> (u32, bool) {
    hero_wounds_for_damage(enemy_def, hero_armor, damage, [city_color, None])
}

/// Poison adds one discard wound for every wound dealt to the hero's hand.
pub(crate) fn total_hero_wounds(hand_wounds: u32, poison: bool) -> u32 {
    hand_wounds + if poison { hand_wounds } else { 0 }
}

/// Unmodified printed hand limit from the hero's level token (ignores Temporal Portal).
pub fn printed_hand_limit(player: &PlayerState) -> u32 {
    mk_data::levels::get_level_stats(player.level).hand_limit
}

/// Knockout triggers when wounds added to hand during a single combat reach or
/// exceed the hero's unmodified hand limit (printed on level token).
pub fn is_knockout_triggered(
    wounds_to_hand_this_combat: u32,
    unmodified_hand_limit: u32,
) -> bool {
    unmodified_hand_limit > 0 && wounds_to_hand_this_combat >= unmodified_hand_limit
}

/// Find the first active `IgnoreNextWound` modifier (*Cloak of Shielding*) targeting `player_id`.
pub(crate) fn find_ignore_next_wound_modifier(
    modifiers: &[ActiveModifier],
    player_id: &PlayerId,
) -> Option<ModifierId> {
    crate::modifiers::modifiers_for(
        modifiers,
        crate::modifiers::ModifierTarget::Player(player_id),
    )
    .find_map(|m| matches!(&m.effect, ModifierEffect::IgnoreNextWound).then(|| m.id.clone()))
}

/// Shared result of resolving an unblocked enemy attack against the hero.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct HeroDamageResolution {
    pub effective_damage: u32,
    pub hand_wounds: u32,
    pub discard_wounds: u32,
    pub total_wounds: u32,
    pub knocked_out: bool,
    pub wound_immunity_consumed: bool,
    pub consumed_damage_reduction_id: Option<ModifierId>,
    pub consumed_ignore_next_wound_id: Option<ModifierId>,
}

/// Shared pure evaluation for manual and auto hero damage assignment.
pub(crate) fn evaluate_hero_damage(
    attack: &EffectiveEnemyAttack,
    player: &PlayerState,
    prior_wounds_to_hand: u32,
    modifiers: &[ActiveModifier],
) -> HeroDamageResolution {
    let raw_damage = attack.remaining_damage();
    let mut effective_damage = raw_damage;
    let mut consumed_damage_reduction_id = None;

    if raw_damage > 0 {
        if let Some((mod_id, reduction)) = crate::modifiers::modifiers_for(
            modifiers,
            crate::modifiers::ModifierTarget::Player(&player.id),
        )
        .find_map(|m| match &m.effect {
            ModifierEffect::HeroDamageReduction { amount, elements }
                if elements.contains(&attack.element) =>
            {
                Some((m.id.clone(), (*amount).max(0) as u32))
            }
            _ => None,
        }) {
            effective_damage = raw_damage.saturating_sub(reduction);
            consumed_damage_reduction_id = Some(mod_id);
        }
    }

    let mut hand_wounds = if effective_damage == 0 || player.armor == 0 {
        0
    } else {
        effective_damage.div_ceil(player.armor)
    };

    // Mist Form powered (Veil of Mist): ignores strictly the first wound and its riders.
    let mut wound_immunity_consumed = false;
    if hand_wounds > 0 && player.flags.contains(PlayerFlags::WOUND_IMMUNITY_ACTIVE) {
        hand_wounds = hand_wounds.saturating_sub(1);
        wound_immunity_consumed = true;
    }

    // Cloak of Shielding: ignores strictly one wound and its riders (bypasses ArcaneImmunity),
    // while preserving Poison/Paralyze/Vampiric/KO math for any remaining wounds.
    let mut consumed_ignore_next_wound_id = None;
    if hand_wounds > 0 {
        if let Some(mod_id) = find_ignore_next_wound_modifier(modifiers, &player.id) {
            hand_wounds = hand_wounds.saturating_sub(1);
            consumed_ignore_next_wound_id = Some(mod_id);
        }
    }

    let discard_wounds = if attack.is_poison { hand_wounds } else { 0 };
    let total_wounds = total_hero_wounds(hand_wounds, attack.is_poison);
    let knocked_out = hand_wounds > 0
        && is_knockout_triggered(
            prior_wounds_to_hand + hand_wounds,
            printed_hand_limit(player),
        );

    HeroDamageResolution {
        effective_damage,
        hand_wounds,
        discard_wounds,
        total_wounds,
        knocked_out,
        wound_immunity_consumed,
        consumed_damage_reduction_id,
        consumed_ignore_next_wound_id,
    }
}

// =============================================================================
// Block resolution
// =============================================================================

/// Result of a block attempt.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BlockResult {
    pub success: bool,
    pub required: u32,
    pub effective_block: u32,
}

/// Resolve a block attempt against a specific enemy attack.
///
/// Swift doubles the required block.
pub fn resolve_block(
    block_elements: &ElementalValues,
    enemy_def: &EnemyDefinition,
    attack_index: usize,
) -> BlockResult {
    resolve_block_with_city(block_elements, enemy_def, attack_index, None)
}

/// Resolve a block attempt with city bonus applied.
pub fn resolve_block_with_city(
    block_elements: &ElementalValues,
    enemy_def: &EnemyDefinition,
    attack_index: usize,
    city_color: Option<BasicManaColor>,
) -> BlockResult {
    let (damage, element, is_swift) =
        get_enemy_attack_info_with_city(enemy_def, attack_index, city_color);

    evaluate_block(block_elements, damage, element, is_swift)
}

pub fn evaluate_block(
    block_elements: &ElementalValues,
    damage: u32,
    element: Element,
    is_swift: bool,
) -> BlockResult {
    let required = if is_swift { damage * 2 } else { damage };
    let effective_block = calculate_effective_block(block_elements, element);

    BlockResult {
        success: effective_block >= required,
        required,
        effective_block,
    }
}

/// Count printed abilities, resistances, and distinct non-physical attack colors
/// on `def` for powered Cold Toughness PvE scaling.
///
/// Returns `0` when the enemy has `ArcaneImmunity`. Reads the static token
/// definition only so site/wall/city bonuses and Interactive Combat dice are
/// excluded, and summoned monsters are evaluated from their own token.
pub fn cold_toughness_bonus_for_enemy(def: &EnemyDefinition) -> u32 {
    if def.abilities.contains(&EnemyAbilityType::ArcaneImmunity) {
        return 0;
    }

    let is_printed_ability = |ability: EnemyAbilityType| -> bool {
        match ability {
            EnemyAbilityType::Fortified
            | EnemyAbilityType::Unfortified
            | EnemyAbilityType::Swift
            | EnemyAbilityType::Brutal
            | EnemyAbilityType::Poison
            | EnemyAbilityType::Paralyze
            | EnemyAbilityType::Summon
            | EnemyAbilityType::SummonGreen
            | EnemyAbilityType::Cumbersome
            | EnemyAbilityType::Vampiric
            | EnemyAbilityType::Elusive
            | EnemyAbilityType::Assassination
            | EnemyAbilityType::Defend
            | EnemyAbilityType::Ambush
            | EnemyAbilityType::Pursuit => true,
            // Attack-element markers are counted via `attacks`/`attack_element` below;
            // ArcaneImmunity already returned 0 above.
            EnemyAbilityType::ColdFireAttack
            | EnemyAbilityType::IceAttack
            | EnemyAbilityType::FireAttack
            | EnemyAbilityType::ArcaneImmunity => false,
        }
    };

    let mut ability_count = def
        .abilities
        .iter()
        .filter(|&&ability| is_printed_ability(ability))
        .count() as u32;

    let mut has_fire_attack = false;
    let mut has_ice_attack = false;
    let mut record_element = |element: Element| match element {
        Element::Physical => {}
        Element::Fire => has_fire_attack = true,
        Element::Ice => has_ice_attack = true,
        Element::ColdFire => {
            has_fire_attack = true;
            has_ice_attack = true;
        }
    };

    if let Some(attacks) = def.attacks {
        let mut seen_attack_abilities = Vec::new();
        for atk in attacks {
            record_element(atk.element);
            if let Some(ability) = atk.ability {
                if ability == EnemyAbilityType::ArcaneImmunity {
                    return 0;
                }
                if is_printed_ability(ability)
                    && !def.abilities.contains(&ability)
                    && !seen_attack_abilities.contains(&ability)
                {
                    seen_attack_abilities.push(ability);
                    ability_count += 1;
                }
            }
        }
    } else {
        record_element(def.attack_element);
    }

    let resistance_count = def.resistances.len() as u32;
    let attack_color_count = u32::from(has_fire_attack) + u32::from(has_ice_attack);

    ability_count + resistance_count + attack_color_count
}

/// Count active `ColdToughnessBlock` modifiers applying to `player_id`.
pub(crate) fn cold_toughness_block_modifier_count(
    modifiers: &[ActiveModifier],
    player_id: &PlayerId,
) -> u32 {
    crate::modifiers::modifiers_for(
        modifiers,
        crate::modifiers::ModifierTarget::Player(player_id),
    )
    .filter(|m| matches!(m.effect, ModifierEffect::ColdToughnessBlock { .. }))
    .count() as u32
}

/// Compute effective block elements against `def`, adding active
/// `ColdToughnessBlock` scaling bonuses to each modifier's element.
pub fn effective_block_elements_for_enemy(
    base: &ElementalValues,
    def: &EnemyDefinition,
    modifiers: &[ActiveModifier],
    player_id: &PlayerId,
) -> ElementalValues {
    let mut effective = *base;
    let mut enemy_bonus: Option<u32> = None;
    for m in crate::modifiers::modifiers_for(
        modifiers,
        crate::modifiers::ModifierTarget::Player(player_id),
    ) {
        if let ModifierEffect::ColdToughnessBlock { element } = m.effect {
            let bonus = *enemy_bonus.get_or_insert_with(|| cold_toughness_bonus_for_enemy(def));
            crate::combat::add_to_elemental(&mut effective, element, bonus);
        }
    }
    effective
}

// =============================================================================
// Attack resolution
// =============================================================================

/// Result of an attack attempt.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AttackResult {
    pub success: bool,
    pub effective_attack: u32,
    pub total_armor: u32,
}

/// Resolve an attack against one or more target enemies.
///
/// Combines target resistances (union), calculates effective attack after
/// resistance halving, sums total armor (Elusive in Attack phase + vampiric/defend bonuses).
/// All-or-nothing: must meet combined armor to defeat all targets.
///
/// `bonus_armor` provides per-enemy instance armor bonuses (vampiric + defend).
/// `removed_resistances` lists resistance elements stripped by modifiers (e.g. Sword of Justice).
pub fn resolve_attack(
    available_elements: &ElementalValues,
    targets: &[(&CombatEnemy, &EnemyDefinition)],
    phase: CombatPhase,
    bonus_armor: &BTreeMap<String, i32>,
) -> AttackResult {
    resolve_attack_with_removed_resistances(
        available_elements, targets, phase, bonus_armor, &[],
    )
}

/// Like `resolve_attack` but with explicit resistance removal.
pub fn resolve_attack_with_removed_resistances(
    available_elements: &ElementalValues,
    targets: &[(&CombatEnemy, &EnemyDefinition)],
    phase: CombatPhase,
    bonus_armor: &BTreeMap<String, i32>,
    removed_resistances: &[ResistanceElement],
) -> AttackResult {
    resolve_attack_with_city(
        available_elements, targets, phase, bonus_armor, removed_resistances, None,
    )
}

/// Like `resolve_attack_with_removed_resistances` but with city armor bonus.
pub fn resolve_attack_with_city(
    available_elements: &ElementalValues,
    targets: &[(&CombatEnemy, &EnemyDefinition)],
    phase: CombatPhase,
    bonus_armor: &BTreeMap<String, i32>,
    removed_resistances: &[ResistanceElement],
    city_color: Option<BasicManaColor>,
) -> AttackResult {
    // Collect definitions for resistance combination
    let defs: Vec<&EnemyDefinition> = targets.iter().map(|(_, def)| *def).collect();
    let mut combined_resistances = combine_resistances(&defs);
    let cold_fire_resisted = !removed_resistances.contains(&ResistanceElement::Fire)
        && !removed_resistances.contains(&ResistanceElement::Ice)
        && defs
            .iter()
            .any(|def| is_attack_resisted(Element::ColdFire, def.resistances));

    // Filter out removed resistances
    combined_resistances.retain(|r| !removed_resistances.contains(r));

    let city_armor = city_armor_bonus(city_color);
    let total_armor: u32 = targets
        .iter()
        .map(|(enemy, def)| {
            let bonus = bonus_armor
                .get(enemy.instance_id.as_str())
                .copied()
                .unwrap_or(0);
            (get_enemy_armor_for_phase(def, phase, enemy.is_blocked) as i32
                + bonus
                + city_armor as i32)
                .max(0) as u32
        })
        .sum();

    finish_attack(
        effective_attack_against_group(
            available_elements,
            &combined_resistances,
            cold_fire_resisted,
        ),
        total_armor,
    )
}

fn finish_attack(effective_attack: u32, total_armor: u32) -> AttackResult {
    AttackResult {
        success: effective_attack >= total_armor,
        effective_attack,
        total_armor,
    }
}

/// Shield marks and Fame a successful attack earns against a Faction Leader.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FactionLeaderAttackOutcome {
    pub enemy_index: usize,
    pub faction: Faction,
    pub leader_armor: u32,
    pub marked_levels: Vec<u8>,
    pub fame_gained: u32,
    pub defeats_leader: bool,
}

/// Whether picking `index` from `eligible` would put a second Faction Leader in one
/// attack declaration.
pub(crate) fn is_second_leader_selection(
    combat: &CombatState,
    eligible: &[CombatInstanceId],
    selected: &[usize],
    index: usize,
) -> bool {
    let is_leader = |i: usize| {
        combat
            .enemies
            .iter()
            .any(|enemy| enemy.instance_id == eligible[i] && enemy.is_faction_leader())
    };
    is_leader(index) && selected.iter().any(|&other| other != index && is_leader(other))
}

/// Levels an attack may still mark, highest first. Synthetic fixtures may omit the
/// scenario marker; they fall back to the level frozen at combat entry.
pub(crate) fn leader_unmarked_levels(state: &GameState, faction: Faction, entry_level: u8) -> Vec<u8> {
    state.faction_leaders.get(&faction).map_or_else(
        || (1..=entry_level).rev().collect(),
        FactionLeaderState::remaining_unmarked_levels,
    )
}

/// Printed Fame for marking one level of `faction`'s leader dial.
pub(crate) fn leader_level_fame(faction: Faction, level: u8) -> u32 {
    let leader_id = mk_data::faction_leaders::leader_id_for_faction(faction);
    mk_data::faction_leaders::get_faction_leader_level_stats(leader_id, level)
        .map_or(0, |stats| stats.enemy_def.fame)
}

impl FactionLeaderAttackOutcome {
    pub fn levels_reduced(&self) -> u8 {
        self.marked_levels.len() as u8
    }
}

pub struct AttackEvaluation {
    pub result: AttackResult,
    /// At most one: an attack may not target two Faction Leaders.
    pub leader_outcomes: Vec<FactionLeaderAttackOutcome>,
    pub target_indices: Vec<usize>,
    pub defend: Vec<DefendAssignment>,
    pub resistances: Vec<ResistanceElement>,
    pub spent_attack: ElementalValues,
    pub siege_only: bool,
}

/// Read-only attack evaluation query delegating to [`evaluate_attack`] for feature encoders.
pub fn evaluate_attack_result(
    state: &GameState,
    player: &PlayerState,
    target_ids: &[CombatInstanceId],
    attack_type: CombatType,
) -> Option<AttackResult> {
    evaluate_attack(state, player, target_ids, attack_type).map(|eval| eval.result)
}

/// Evaluate the same declared attack for the legal set, execution and projections.
pub fn evaluate_attack(
    state: &GameState,
    player: &PlayerState,
    target_ids: &[CombatInstanceId],
    attack_type: CombatType,
) -> Option<AttackEvaluation> {
    let combat = state.combat.as_ref()?;
    let modifiers = &state.active_modifiers;
    let mut target_indices = Vec::with_capacity(target_ids.len());
    let mut targets = Vec::with_capacity(target_ids.len());
    let mut siege_only = false;
    let mut leader_target = None;
    for target_id in target_ids {
        let (index, enemy) = combat.enemies.iter().enumerate().find(|(_, enemy)| {
            enemy.instance_id == *target_id
                && !enemy.is_defeated
                && is_targetable_by_player_effects(enemy)
                && player_faces_enemy(combat, player.id.as_str(), enemy)
        })?;
        let def = enemy_definition(enemy)?;
        if enemy.is_faction_leader() {
            // One leader per attack, and one attack per leader per phase.
            if leader_target.is_some()
                || combat.has_attacked_faction_leader_in_phase(&enemy.instance_id, &player.id)
            {
                return None;
            }
            leader_target = Some(index);
        }
        if combat.phase == CombatPhase::RangedSiege {
            let fortification =
                enemy_fortification(combat, enemy, def, modifiers, Some(&player.id));
            if !fortification.allows(attack_type) {
                return None;
            }
            siege_only |= fortification == Fortification::Single;
        }
        target_indices.push(index);
        targets.push((enemy, def));
    }
    if targets.is_empty() {
        return None;
    }

    let select_pool = |attack: &AccumulatedAttack| match combat.phase {
        CombatPhase::RangedSiege => {
            if siege_only {
                attack.siege_elements
            } else {
                add_elements(&attack.siege_elements, &attack.ranged_elements)
            }
        }
        CombatPhase::Attack => add_elements(
            &attack.normal_elements,
            &add_elements(&attack.ranged_elements, &attack.siege_elements),
        ),
        _ => match attack_type {
            CombatType::Melee => attack.normal_elements,
            CombatType::Ranged => attack.ranged_elements,
            CombatType::Siege => attack.siege_elements,
        },
    };
    // Subtract assigned amounts and Possess exclusions per pool before combining pools.
    let mut remaining = unspent_attack(&player.combat_accumulator);
    let (excluded_normal, excluded_siege) =
        crate::modifiers::possess_excluded_elements(modifiers, &player.id, target_ids);
    remaining.normal_elements = subtract_elements(&remaining.normal_elements, &excluded_normal);
    remaining.siege_elements = subtract_elements(&remaining.siege_elements, &excluded_siege);
    let spent_attack = select_pool(&remaining);
    let mut available = spent_attack;
    if combat.phase == CombatPhase::Attack
        && crate::modifiers::modifiers_for(
            modifiers,
            crate::modifiers::ModifierTarget::Player(&player.id),
        )
        .any(|modifier| matches!(modifier.effect, ModifierEffect::DoublePhysicalAttacks))
    {
        available.physical *= 2;
    }

    let defend = plan_defend(
        combat
            .enemies
            .iter()
            .filter(|enemy| player_faces_enemy(combat, player.id.as_str(), enemy)),
        target_ids,
        &combat.used_defend,
        &combat.defend_bonuses,
        modifiers,
        Some(&player.id),
    );
    let mut resistances = Vec::new();
    let mut cold_fire_resisted = false;
    let mut total_armor = 0;
    let mut leader_armor = 0;
    for (enemy, def) in &targets {
        if let Some(bonus) = combat.per_enemy_attack.get(enemy.instance_id.as_str()) {
            available = add_elements(&available, &select_pool(bonus));
        }
        let target_resistances = def.resistances.iter().copied().filter(|&resist| {
            !modifiers.iter().any(|modifier| {
                resistance_removed(modifier, &enemy.instance_id, resist, Some(&player.id))
            })
        });
        let mut has_fire = false;
        let mut has_ice = false;
        for resist in target_resistances {
            has_fire |= resist == ResistanceElement::Fire;
            has_ice |= resist == ResistanceElement::Ice;
            if !resistances.contains(&resist) {
                resistances.push(resist);
            }
        }
        cold_fire_resisted |= has_fire && has_ice;
        let new_defend = defend
            .iter()
            .find(|assignment| assignment.target == enemy.instance_id)
            .map_or(0, |assignment| assignment.bonus);
        let armor = effective_enemy_armor(
            combat,
            enemy,
            def,
            modifiers,
            &player.id,
            new_defend,
        );
        if enemy.is_faction_leader() {
            leader_armor = armor;
        }
        total_armor += armor;
    }

    let result = finish_attack(
        effective_attack_against_group(&available, &resistances, cold_fire_resisted),
        total_armor,
    );
    let mut leader_outcomes = Vec::new();
    if let Some(index) = leader_target {
        let enemy = &combat.enemies[index];
        let CombatEnemyOrigin::FactionLeader { faction, level, .. } = enemy.origin else {
            return None;
        };
        let unmarked = leader_unmarked_levels(state, faction, level);
        if unmarked.is_empty() {
            return None;
        }
        if result.success {
            // The first level costs the leader's armor; each further level costs it again.
            let other_armor = total_armor - leader_armor;
            let affordable = (result.effective_attack - other_armor) / leader_armor.max(1);
            let levels = (affordable as usize).clamp(1, unmarked.len());
            let marked_levels = unmarked[..levels].to_vec();
            let fame_gained = marked_levels
                .iter()
                .map(|&lvl| leader_level_fame(faction, lvl))
                .sum();
            leader_outcomes.push(FactionLeaderAttackOutcome {
                enemy_index: index,
                faction,
                leader_armor,
                defeats_leader: marked_levels.contains(&1),
                marked_levels,
                fame_gained,
            });
        }
    }
    Some(AttackEvaluation {
        result,
        leader_outcomes,
        target_indices,
        defend,
        resistances,
        spent_attack,
        siege_only,
    })
}

pub fn effective_enemy_armor(
    combat: &CombatState,
    enemy: &CombatEnemy,
    def: &EnemyDefinition,
    modifiers: &[ActiveModifier],
    player_id: &PlayerId,
    new_defend: u32,
) -> u32 {
    effective_enemy_armor_for_phase(
        combat,
        enemy,
        def,
        modifiers,
        player_id,
        new_defend,
        None,
    )
}

pub(crate) fn effective_enemy_armor_for_phase(
    combat: &CombatState,
    enemy: &CombatEnemy,
    def: &EnemyDefinition,
    modifiers: &[ActiveModifier],
    player_id: &PlayerId,
    new_defend: u32,
    phase_override: Option<(CombatPhase, bool)>,
) -> u32 {
    let (phase, is_blocked) = phase_override.unwrap_or((combat.phase, enemy.is_blocked));
    let id = enemy.instance_id.as_str();
    let effects = EnemyModifiers::new(def, id, modifiers, Some(player_id));
    let vampiric = combat.vampiric_armor_bonus.get(id).copied().unwrap_or(0);
    let defend = combat.defend_bonuses.get(id).copied().unwrap_or(0) + new_defend;
    let city_colors = effective_city_colors_for_enemy(combat, enemy);
    let armor = if effects
        .nullifiers(EnemyAbilityType::Elusive)
        .next()
        .is_some()
    {
        def.armor
    } else {
        get_enemy_armor_for_phase(def, phase, is_blocked)
    };
    let base = armor
        + vampiric
        + defend
        + city_armor_bonus_multi(city_colors)
        + interactive_combat_armor_bonus(combat, enemy, phase);
    if has_ability(def, EnemyAbilityType::ArcaneImmunity) {
        return base;
    }
    let (change, minimum) = get_enemy_armor_modifier_for_player(
        modifiers,
        enemy,
        Some(player_id),
    );
    if change == 0 {
        base
    } else {
        (base as i32 + change).max(minimum as i32) as u32
    }
}

/// Interactive Combat (`#488`): White gives `+1` Armor in RangedSiege; Blue gives `+1` Armor in Attack.
pub(crate) fn interactive_combat_armor_bonus(
    combat: &CombatState,
    enemy: &CombatEnemy,
    phase: CombatPhase,
) -> u32 {
    let Some(ic) = combat.interactive_combat.as_ref() else {
        return 0;
    };
    if ic.target_enemy_instance_id != enemy.instance_id {
        return 0;
    }
    match (ic.selected_color, phase) {
        (Some(ManaColor::White), CombatPhase::RangedSiege)
        | (Some(ManaColor::Blue), CombatPhase::Attack) => 1,
        _ => 0,
    }
}

/// Interactive Combat (`#488`): Red gives `+1` Attack to each of the target enemy's attacks.
pub(crate) fn interactive_combat_attack_bonus(
    combat: &CombatState,
    enemy: &CombatEnemy,
) -> u32 {
    let Some(ic) = combat.interactive_combat.as_ref() else {
        return 0;
    };
    if ic.target_enemy_instance_id == enemy.instance_id
        && ic.selected_color == Some(ManaColor::Red)
    {
        1
    } else {
        0
    }
}

// =============================================================================
// Hero damage calculation
// =============================================================================

/// Calculate wounds dealt to the hero from an unblocked enemy attack.
///
/// wounds = ceil(effective_damage / hero_armor)
/// Brutal doubles the damage. Returns (wound_count, is_poison).
pub fn calculate_hero_wounds(
    enemy_def: &EnemyDefinition,
    attack_index: usize,
    hero_armor: u32,
) -> (u32, bool) {
    let (damage, _element, _is_swift) = get_enemy_attack_info(enemy_def, attack_index);
    hero_wounds_for_damage(enemy_def, hero_armor, damage, [None, None])
}

// =============================================================================
// Defend auto-assignment
// =============================================================================

/// Auto-assign defend bonuses from undefeated Defend enemies to attacked targets.
///
/// Each Defend enemy can protect ONE target per combat (tracked in `used_defend`).
/// Returns a map of target_instance_id → total defend bonus.
///
#[derive(Debug, PartialEq, Eq)]
pub struct DefendAssignment {
    pub defender: CombatInstanceId,
    pub target: CombatInstanceId,
    pub bonus: u32,
}

/// Each unused defender protects the next target without a persisted Defend bonus.
fn plan_defend<'a>(
    enemies: impl Iterator<Item = &'a CombatEnemy>,
    target_ids: &[CombatInstanceId],
    used_defend: &BTreeMap<String, String>,
    defend_bonuses: &BTreeMap<String, u32>,
    modifiers: &[ActiveModifier],
    player_id: Option<&PlayerId>,
) -> Vec<DefendAssignment> {
    let defenders = enemies.filter_map(|enemy| {
        if enemy.is_defeated || used_defend.contains_key(enemy.instance_id.as_str()) {
            return None;
        }
        let def = enemy_definition(enemy)?;
        let bonus = def.defend.filter(|_| {
            effective_enemy_has_ability(
                def,
                enemy.instance_id.as_str(),
                player_id,
                EnemyAbilityType::Defend,
                modifiers,
            )
        })?;
        Some((&enemy.instance_id, bonus))
    });

    target_ids
        .iter()
        .filter(|target| !defend_bonuses.contains_key(target.as_str()))
        .zip(defenders)
        .map(|(target, (defender, bonus))| DefendAssignment {
            defender: defender.clone(),
            target: target.clone(),
            bonus,
        })
        .collect()
}

/// Calculate wounds from pre-computed damage (after cumbersome reduction).
///
/// Like `calculate_hero_wounds` but uses the provided damage instead of the enemy def's base.
/// Brutal still doubles the provided damage.
pub fn calculate_hero_wounds_with_damage(
    enemy_def: &EnemyDefinition,
    _attack_index: usize,
    hero_armor: u32,
    damage: u32,
) -> (u32, bool) {
    hero_wounds_for_damage(enemy_def, hero_armor, damage, [None, None])
}

// =============================================================================
// Unit damage calculation
// =============================================================================

/// Result of assigning an attack to a unit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnitDamageResult {
    pub unit_destroyed: bool,
    pub unit_wounded: bool,
    /// True when a Poison attack wounds the unit (gives 2 Wound cards instead of 1).
    pub unit_poisoned: bool,
    /// Whether a resistance was consumed for this damage calculation.
    pub resistance_used: bool,
    /// Amount of incoming damage absorbed by this unit.
    pub damage_absorbed: u32,
    /// Unabsorbed leftover damage that must still be assigned to another unit or the hero.
    pub remaining_damage: u32,
}

fn attached_banner_count(
    player: &PlayerState,
    unit_instance_id: &UnitInstanceId,
    banner_id: &str,
) -> u32 {
    player
        .attached_banners
        .iter()
        .filter(|b| {
            b.unit_instance_id == *unit_instance_id
                && crate::action_pipeline::effective_banner_id(player, b) == banner_id
        })
        .count() as u32
}

/// Count copies of basic (attached) Banner of Glory assigned to `unit_instance_id`.
pub(crate) fn attached_banner_of_glory_count(
    player: &PlayerState,
    unit_instance_id: &UnitInstanceId,
) -> u32 {
    attached_banner_count(player, unit_instance_id, CARD_BANNER_OF_GLORY)
}

/// Count copies of basic (attached) Banner of Protection assigned to `unit_instance_id`.
fn attached_banner_of_protection_count(
    player: &PlayerState,
    unit_instance_id: &UnitInstanceId,
) -> u32 {
    attached_banner_count(player, unit_instance_id, CARD_BANNER_OF_PROTECTION)
}

/// Returns true if `banner` is an unused Banner of Fortitude attached to `unit_instance_id`.
pub(crate) fn is_ready_banner_of_fortitude(
    player: &PlayerState,
    banner: &BannerAttachment,
    unit_instance_id: &UnitInstanceId,
) -> bool {
    crate::action_pipeline::effective_banner_id(player, banner) == CARD_BANNER_OF_FORTITUDE
        && banner.unit_instance_id == *unit_instance_id
        && !banner.is_used_this_round
}

/// Shared result of resolving an unblocked enemy attack against a unit,
/// including effective armor/resistances and Banner of Fortitude interception.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct UnitDamageResolution {
    pub unit_destroyed: bool,
    pub unit_wounded: bool,
    /// True when a Poison attack wounds the unit (2 Wounds, not negated by Fortitude).
    pub unit_poisoned: bool,
    /// True when Banner of Fortitude intercepts and negates the wound (or unwounded Paralyze).
    pub fortitude_negated: bool,
    /// True when resistance or Fortitude was used (locks the unit out for the rest of combat).
    pub sets_used_resistance: bool,
    /// Amount of incoming damage absorbed by this unit.
    pub damage_absorbed: u32,
    /// Unabsorbed leftover damage that must still be assigned to another unit or the hero.
    pub remaining_damage: u32,
}

impl UnitDamageResolution {
    /// True when the unit suffered a wound (including destruction from Paralyze or being already wounded).
    pub(crate) fn took_wound(&self) -> bool {
        self.unit_wounded || self.unit_destroyed
    }
}

/// Shared pure evaluation for manual unit damage assignment and search redirect projection.
///
/// Computes effective armor and resistances, applies `calculate_unit_damage`, and evaluates
/// Banner of Fortitude interception (negating wounds or unwounded Paralyze destruction, never
/// destruction of an already-wounded unit). State mutations remain the caller's responsibility.
pub(crate) fn evaluate_unit_damage(
    attack: &EffectiveEnemyAttack,
    player: &PlayerState,
    unit_idx: usize,
    unit_def: &UnitDefinition,
    modifiers: &[ActiveModifier],
) -> UnitDamageResolution {
    let unit = &player.units[unit_idx];
    let unit_resistances =
        effective_unit_resistances(player, unit_idx, unit_def.resistances, modifiers);
    let effective_armor = effective_unit_armor(player, unit_idx, unit_def.armor, modifiers);
    let raw = calculate_unit_damage(
        attack.remaining_damage(),
        attack.element,
        attack.is_poison,
        attack.is_paralyze,
        effective_armor,
        unit.wounded,
        unit.used_resistance_this_combat,
        &unit_resistances,
    );

    // Banner of Fortitude: "when the Unit is about to get wounded, flip this card
    // to ignore the wound and any additional effects from it" (including Paralyze).
    // Fortitude does NOT prevent destruction of an already-wounded unit.
    let fortitude_eligible =
        raw.unit_wounded || (raw.unit_destroyed && attack.is_paralyze && !unit.wounded);
    let fortitude_negated = fortitude_eligible
        && player
            .attached_banners
            .iter()
            .any(|b| is_ready_banner_of_fortitude(player, b, &unit.instance_id));

    let unit_destroyed = raw.unit_destroyed && !fortitude_negated;
    let unit_wounded = raw.unit_wounded && !fortitude_negated;
    let unit_poisoned = raw.unit_poisoned && !fortitude_negated;
    let sets_used_resistance = !unit_destroyed && (raw.resistance_used || fortitude_negated);

    UnitDamageResolution {
        unit_destroyed,
        unit_wounded,
        unit_poisoned,
        fortitude_negated,
        sets_used_resistance,
        damage_absorbed: raw.damage_absorbed,
        remaining_damage: raw.remaining_damage,
    }
}

/// Compute effective unit resistances: printed `unit_def.resistances` unioned with
/// attached Banner of Protection (Fire, Ice) and modifier-granted `GrantResistances`
/// (AllUnits or OneUnit for this unit), deduplicated.
pub(crate) fn effective_unit_resistances(
    player: &PlayerState,
    unit_idx: usize,
    printed_resistances: &[ResistanceElement],
    modifiers: &[ActiveModifier],
) -> Vec<ResistanceElement> {
    let mut resistances = Vec::new();
    for &r in printed_resistances {
        if !resistances.contains(&r) {
            resistances.push(r);
        }
    }
    if let Some(unit) = player.units.get(unit_idx) {
        if attached_banner_of_protection_count(player, &unit.instance_id) > 0 {
            for r in [ResistanceElement::Fire, ResistanceElement::Ice] {
                if !resistances.contains(&r) {
                    resistances.push(r);
                }
            }
        }
    }
    for m in crate::modifiers::modifiers_for(
        modifiers,
        crate::modifiers::ModifierTarget::Unit {
            owner_id: &player.id,
            unit_index: Some(unit_idx),
        },
    ) {
        if let ModifierEffect::GrantResistances {
            resistances: granted,
        } = &m.effect
        {
            for &r in granted {
                if !resistances.contains(&r) {
                    resistances.push(r);
                }
            }
        }
    }
    resistances
}

/// Determine the Red/Blue element restriction implied by a PvP modifier source
/// (Red cards cannot affect Fire-resistant units; Blue cards cannot affect Ice-resistant units;
/// UE dual-color AAs check both printed colors).
pub(crate) fn pvp_source_excluded_resistance(
    source: &mk_types::modifier::ModifierSource,
    explicit_exclude: Option<ResistanceElement>,
) -> Option<ResistanceElement> {
    if let mk_types::modifier::ModifierSource::Card { card_id, .. } = source {
        if mk_data::cards::card_has_color(card_id.as_str(), mk_types::enums::BasicManaColor::Red) {
            return Some(ResistanceElement::Fire);
        }
        if mk_data::cards::card_has_color(card_id.as_str(), mk_types::enums::BasicManaColor::Blue) {
            return Some(ResistanceElement::Ice);
        }
    }
    explicit_exclude
}

/// Compute effective unit resistances in PvP (subtracting opponent `Remove*Resistance`
/// modifiers while honoring Red/Blue card color exclusions against base resistances).
pub(crate) fn pvp_effective_unit_resistances(
    state: &GameState,
    owner_idx: usize,
    unit_idx: usize,
) -> Vec<ResistanceElement> {
    let Some(owner) = state.players.get(owner_idx) else {
        return Vec::new();
    };
    let Some(unit) = owner.units.get(unit_idx) else {
        return Vec::new();
    };
    let Some(unit_def) = mk_data::units::get_unit(unit.unit_id.as_str()) else {
        return Vec::new();
    };
    let base = effective_unit_resistances(owner, unit_idx, unit_def.resistances, &state.active_modifiers);
    let Some(pvp) = state.pvp_combat.as_deref() else {
        return base;
    };
    let Some(opponent_idx) = crate::pvp::pvp_opponent_idx(pvp, owner_idx) else {
        return base;
    };
    let opponent_id = &state.players[opponent_idx].id;

    let mut resistances = base.clone();
    for m in crate::modifiers::modifiers_for(
        &state.active_modifiers,
        crate::modifiers::ModifierTarget::Enemy {
            enemy_instance_id: unit.instance_id.as_str(),
            acting_player_id: Some(opponent_id),
        },
    ) {
        if pvp_source_excluded_resistance(&m.source, None).is_some_and(|r| resistances.contains(&r)) {
            continue;
        }
        match &m.effect {
            ModifierEffect::RemoveResistances => resistances.clear(),
            ModifierEffect::RemovePhysicalResistance => {
                resistances.retain(|&r| r != ResistanceElement::Physical);
            }
            ModifierEffect::RemoveFireResistance => {
                resistances.retain(|&r| r != ResistanceElement::Fire);
            }
            ModifierEffect::RemoveIceResistance => {
                resistances.retain(|&r| r != ResistanceElement::Ice);
            }
            _ => {}
        }
    }
    resistances
}

/// Compute effective unit armor after `UnitArmorBonus` modifiers and attached
/// Banner of Glory / Banner of Protection.
pub(crate) fn effective_unit_armor(
    player: &PlayerState,
    unit_idx: usize,
    base_armor: u32,
    modifiers: &[ActiveModifier],
) -> u32 {
    let modifier_bonus: i32 = crate::modifiers::modifiers_for(
        modifiers,
        crate::modifiers::ModifierTarget::Unit {
            owner_id: &player.id,
            unit_index: Some(unit_idx),
        },
    )
    .filter_map(|m| match &m.effect {
        ModifierEffect::UnitArmorBonus { amount } => Some(*amount),
        _ => None,
    })
    .sum();
    let unit_instance_id = &player.units[unit_idx].instance_id;
    let attached_bonus = (attached_banner_of_glory_count(player, unit_instance_id)
        + attached_banner_of_protection_count(player, unit_instance_id))
        as i32;
    (base_armor as i32 + modifier_bonus + attached_bonus).max(0) as u32
}

/// Compute effective unit armor in PvP, applying opponent `EnemyStat(Armor)` modifiers
/// (clamped to minimum `>= 1`) after owner armor buffs, honoring post-removal resistances
/// for Red/Blue exclusions so resistance strips unlock subsequent effects.
pub fn pvp_effective_unit_armor(
    state: &GameState,
    owner_idx: usize,
    unit_idx: usize,
) -> Option<u32> {
    let owner = state.players.get(owner_idx)?;
    let unit = owner.units.get(unit_idx)?;
    let unit_def = mk_data::units::get_unit(unit.unit_id.as_str())?;
    let base = effective_unit_armor(owner, unit_idx, unit_def.armor, &state.active_modifiers);
    let Some(pvp) = state.pvp_combat.as_deref() else {
        return Some(base);
    };
    let Some(opponent_idx) = crate::pvp::pvp_opponent_idx(pvp, owner_idx) else {
        return Some(base);
    };
    let opponent_id = &state.players[opponent_idx].id;
    let resists = pvp_effective_unit_resistances(state, owner_idx, unit_idx);
    let is_fortified = crate::pvp::is_pvp_fortified_for_player(state, pvp, opponent_idx);

    let (any_applied, total_change, max_min) = aggregate_enemy_stat_modifiers(
        &state.active_modifiers,
        unit.instance_id.as_str(),
        Some(opponent_id),
        ModEnemyStat::Armor,
        None,
        is_fortified,
        |m, exclude_resistance| {
            pvp_source_excluded_resistance(&m.source, exclude_resistance)
                .is_some_and(|r| resists.contains(&r))
        },
    );

    if any_applied {
        Some((base as i32 + total_change).max(max_min.max(1) as i32) as u32)
    } else {
        Some(base)
    }
}

/// Aggregate opponent `EnemyStat(Attack)` modifiers targeting `owner_idx`'s unit in PvP.
/// Returns `Some((delta, floor))` if at least one matching modifier applies.
pub(crate) fn pvp_unit_attack_modifier(
    state: &GameState,
    owner_idx: usize,
    unit_idx: usize,
) -> Option<(i32, u32)> {
    let pvp = state.pvp_combat.as_deref()?;
    let opponent_idx = crate::pvp::pvp_opponent_idx(pvp, owner_idx)?;
    let owner = state.players.get(owner_idx)?;
    let unit = owner.units.get(unit_idx)?;
    let opponent_id = &state.players[opponent_idx].id;
    let resists = pvp_effective_unit_resistances(state, owner_idx, unit_idx);

    let (any_applied, delta, max_min) = aggregate_enemy_stat_modifiers(
        &state.active_modifiers,
        unit.instance_id.as_str(),
        Some(opponent_id),
        ModEnemyStat::Attack,
        None,
        false,
        |m, exclude_resistance| {
            pvp_source_excluded_resistance(&m.source, exclude_resistance)
                .is_some_and(|r| resists.contains(&r))
        },
    );
    any_applied.then_some((delta, max_min))
}

/// Whether any non-zero element in `attack_elements` is resisted by `unit_resistances`.
///
/// Used by PvP Damage Assignment (`#456`, rulebook pp. 11 & 19): if a Unit resists
/// at least one element included in the attack, its effective Armor is doubled.
pub fn pvp_attack_resisted_by_unit(
    attack_elements: &ElementalValues,
    unit_resistances: &[ResistanceElement],
) -> bool {
    (attack_elements.physical > 0 && is_attack_resisted(Element::Physical, unit_resistances))
        || (attack_elements.fire > 0 && is_attack_resisted(Element::Fire, unit_resistances))
        || (attack_elements.ice > 0 && is_attack_resisted(Element::Ice, unit_resistances))
        || (attack_elements.cold_fire > 0
            && is_attack_resisted(Element::ColdFire, unit_resistances))
}

/// Damage required to wound a PvP Unit given its effective Armor, attack elements,
/// and effective resistances (doubles Armor when any included element is resisted).
pub fn pvp_unit_wound_damage_cost(
    base_armor: u32,
    attack_elements: &ElementalValues,
    unit_resistances: &[ResistanceElement],
) -> u32 {
    if pvp_attack_resisted_by_unit(attack_elements, unit_resistances) {
        base_armor.saturating_mul(2)
    } else {
        base_armor
    }
}

/// Compute the full PvP damage required to wound `state.players[blocker_idx].units[unit_idx]`,
/// applying `pvp_effective_unit_armor` and `pvp_effective_unit_resistances` before doubling.
pub fn pvp_unit_effective_damage_cost(
    state: &GameState,
    blocker_idx: usize,
    unit_idx: usize,
    attack_elements: &ElementalValues,
) -> Option<u32> {
    let armor = pvp_effective_unit_armor(state, blocker_idx, unit_idx)?;
    let resists = pvp_effective_unit_resistances(state, blocker_idx, unit_idx);
    Some(pvp_unit_wound_damage_cost(armor, attack_elements, &resists))
}

/// Calculate result of assigning remaining enemy attack damage to a unit.
///
/// Per Mage Knight rulebook (Assign Damage Phase, steps 4 & 6):
/// - Zero damage is a no-op.
/// - Resistant unwounded unit (resistance unused this combat):
///   1. Subtract `unit_armor` without wounding. If 0 remains, no Wound and no Poison/Paralyze.
///   2. Otherwise wound (or destroy if Paralyze) and subtract `unit_armor` a second time (2×Armor total).
/// - Non-resistant unit:
///   - Any damage > 0 wounds the unit (2 Wounds if Poison; destroyed if Paralyze or already wounded)
///     and subtracts `unit_armor`, carrying over any excess.
#[allow(clippy::too_many_arguments)] // attack + unit properties are cohesive
pub fn calculate_unit_damage(
    remaining_damage: u32,
    attack_element: Element,
    is_poison: bool,
    is_paralyze: bool,
    unit_armor: u32,
    unit_wounded: bool,
    used_resistance_this_combat: bool,
    unit_resistances: &[ResistanceElement],
) -> UnitDamageResult {
    if remaining_damage == 0 {
        return UnitDamageResult {
            unit_destroyed: false,
            unit_wounded: false,
            unit_poisoned: false,
            resistance_used: false,
            damage_absorbed: 0,
            remaining_damage: 0,
        };
    }

    let can_resist = !unit_wounded
        && !used_resistance_this_combat
        && is_attack_resisted(attack_element, unit_resistances);

    let leftover = if can_resist {
        let after_resist = remaining_damage.saturating_sub(unit_armor);
        if after_resist == 0 {
            return UnitDamageResult {
                unit_destroyed: false,
                unit_wounded: false,
                unit_poisoned: false,
                resistance_used: true,
                damage_absorbed: remaining_damage,
                remaining_damage: 0,
            };
        }
        after_resist.saturating_sub(unit_armor)
    } else {
        remaining_damage.saturating_sub(unit_armor)
    };

    let damage_absorbed = remaining_damage - leftover;
    if is_paralyze || unit_wounded {
        UnitDamageResult {
            unit_destroyed: true,
            unit_wounded: false,
            unit_poisoned: false,
            resistance_used: can_resist,
            damage_absorbed,
            remaining_damage: leftover,
        }
    } else {
        UnitDamageResult {
            unit_destroyed: false,
            unit_wounded: true,
            unit_poisoned: is_poison,
            resistance_used: can_resist,
            damage_absorbed,
            remaining_damage: leftover,
        }
    }
}

/// Subtract element-wise: a - b, clamped to 0.
pub fn subtract_elements(a: &ElementalValues, b: &ElementalValues) -> ElementalValues {
    ElementalValues {
        physical: a.physical.saturating_sub(b.physical),
        fire: a.fire.saturating_sub(b.fire),
        ice: a.ice.saturating_sub(b.ice),
        cold_fire: a.cold_fire.saturating_sub(b.cold_fire),
    }
}

/// Difference between post- and pre-attack accumulator snapshots, clamped to 0.
pub(crate) fn attack_accumulator_delta(
    pre: &AccumulatedAttack,
    post: &AccumulatedAttack,
) -> AccumulatedAttack {
    AccumulatedAttack {
        normal: post.normal.saturating_sub(pre.normal),
        normal_elements: subtract_elements(&post.normal_elements, &pre.normal_elements),
        ranged: post.ranged.saturating_sub(pre.ranged),
        ranged_elements: subtract_elements(&post.ranged_elements, &pre.ranged_elements),
        siege: post.siege.saturating_sub(pre.siege),
        siege_elements: subtract_elements(&post.siege_elements, &pre.siege_elements),
    }
}

/// The attack a player still has: everything generated, less what earlier attacks spent.
pub fn unspent_attack(accumulator: &CombatAccumulator) -> AccumulatedAttack {
    let CombatAccumulator {
        attack,
        assigned_attack: spent,
        ..
    } = accumulator;
    let normal_elements = subtract_elements(&attack.normal_elements, &spent.normal_elements);
    let ranged_elements = subtract_elements(&attack.ranged_elements, &spent.ranged_elements);
    let siege_elements = subtract_elements(&attack.siege_elements, &spent.siege_elements);
    AccumulatedAttack {
        normal: normal_elements.total(),
        ranged: ranged_elements.total(),
        siege: siege_elements.total(),
        normal_elements,
        ranged_elements,
        siege_elements,
    }
}

/// Add element-wise.
pub fn add_elements(a: &ElementalValues, b: &ElementalValues) -> ElementalValues {
    ElementalValues {
        physical: a.physical + b.physical,
        fire: a.fire + b.fire,
        ice: a.ice + b.ice,
        cold_fire: a.cold_fire + b.cold_fire,
    }
}

// =============================================================================
// Modifier query helpers (for SelectCombatEnemy abilities)
// =============================================================================

use mk_types::modifier::{
    ActiveModifier, EnemyStat as ModEnemyStat, ModifierEffect, ModifierScope, ModifierSource,
};

/// Check if an enemy's attacks are skipped via EnemySkipAttack modifier.
pub fn is_enemy_attacks_skipped(modifiers: &[ActiveModifier], enemy_id: &str) -> bool {
    is_enemy_attacks_skipped_for_player(modifiers, enemy_id, None)
}

/// Check if an enemy's attacks are skipped for the given acting player.
pub(crate) fn is_enemy_attacks_skipped_for_player(
    modifiers: &[ActiveModifier],
    enemy_id: &str,
    player_id: Option<&PlayerId>,
) -> bool {
    if enemy_id == VOLKARE_COMBAT_INSTANCE_ID {
        return false;
    }
    crate::modifiers::modifiers_for(
        modifiers,
        crate::modifiers::ModifierTarget::Enemy {
            enemy_instance_id: enemy_id,
            acting_player_id: player_id,
        },
    )
    .any(|m| matches!(&m.effect, ModifierEffect::EnemySkipAttack))
}

/// Get armor adjustment from EnemyStat(Armor) modifiers. Returns (total_change, max_minimum).
pub fn get_enemy_armor_modifier(
    modifiers: &[ActiveModifier],
    enemy: &CombatEnemy,
) -> (i32, u32) {
    get_enemy_armor_modifier_for_player(modifiers, enemy, None)
}

/// Shared aggregator for `ModifierEffect::EnemyStat` across PvE enemies and PvP opponent units.
fn aggregate_enemy_stat_modifiers(
    modifiers: &[ActiveModifier],
    enemy_instance_id: &str,
    acting_player_id: Option<&PlayerId>,
    stat: ModEnemyStat,
    attack_index: Option<usize>,
    is_fortified: bool,
    is_excluded: impl Fn(&ActiveModifier, Option<ResistanceElement>) -> bool,
) -> (bool, i32, u32) {
    let mut any_applied = false;
    let mut total_change = 0i32;
    let mut max_minimum = 0u32;
    for m in crate::modifiers::modifiers_for(
        modifiers,
        crate::modifiers::ModifierTarget::Enemy {
            enemy_instance_id,
            acting_player_id,
        },
    ) {
        if let ModifierEffect::EnemyStat {
            stat: mod_stat,
            amount,
            fortified_amount,
            minimum,
            attack_index: mod_attack_index,
            exclude_resistance,
            ..
        } = &m.effect
        {
            if *mod_stat != stat {
                continue;
            }
            if let (Some(idx), Some(target_idx)) = (attack_index, mod_attack_index) {
                if *target_idx as usize != idx {
                    continue;
                }
            }
            if is_excluded(m, *exclude_resistance) {
                continue;
            }
            let effective_amt = if is_fortified {
                fortified_amount.unwrap_or(*amount)
            } else {
                *amount
            };
            total_change += effective_amt;
            if *minimum > max_minimum {
                max_minimum = *minimum;
            }
            any_applied = true;
        }
    }
    (any_applied, total_change, max_minimum)
}

/// Get armor adjustment from EnemyStat(Armor) modifiers scoped to an optional acting player.
pub(crate) fn get_enemy_armor_modifier_for_player(
    modifiers: &[ActiveModifier],
    enemy: &CombatEnemy,
    player_id: Option<&PlayerId>,
) -> (i32, u32) {
    let (_, total_change, max_minimum) = aggregate_enemy_stat_modifiers(
        modifiers,
        enemy.instance_id.as_str(),
        player_id,
        ModEnemyStat::Armor,
        None,
        false,
        |_, exclude_resistance| {
            exclude_resistance.is_some_and(|r| enemy_has_resistance(modifiers, enemy, r, player_id))
        },
    );
    (total_change, max_minimum)
}

/// Get attack adjustment from EnemyStat(Attack) modifiers for a specific attack index.
/// Returns (total_change, max_minimum).
pub fn get_enemy_attack_modifier(
    modifiers: &[ActiveModifier],
    enemy: &CombatEnemy,
    attack_index: usize,
) -> (i32, u32) {
    get_enemy_attack_modifier_for_player(modifiers, enemy, attack_index, None)
}

/// Get attack adjustment from EnemyStat(Attack) modifiers scoped to an optional acting player.
pub(crate) fn get_enemy_attack_modifier_for_player(
    modifiers: &[ActiveModifier],
    enemy: &CombatEnemy,
    attack_index: usize,
    player_id: Option<&PlayerId>,
) -> (i32, u32) {
    let (_, total_change, max_minimum) = aggregate_enemy_stat_modifiers(
        modifiers,
        enemy.instance_id.as_str(),
        player_id,
        ModEnemyStat::Attack,
        Some(attack_index),
        false,
        |_, exclude_resistance| {
            exclude_resistance.is_some_and(|r| enemy_has_resistance(modifiers, enemy, r, player_id))
        },
    );
    (total_change, max_minimum)
}

pub fn player_faces_enemy(
    combat: &CombatState,
    player_id: &str,
    enemy: &CombatEnemy,
) -> bool {
    let assignment_id = enemy
        .summoned_by_instance_id
        .as_ref()
        .unwrap_or(&enemy.instance_id);
    crate::cooperative_assault::is_enemy_assigned_to_player(
        &combat.enemy_assignments,
        player_id,
        assignment_id.as_str(),
    )
}

/// Active (undefeated, non-hidden) combat enemies with resolved definitions,
/// optionally filtered to those faced by `player_id`.
pub(crate) fn active_faced_enemies<'a>(
    combat: &'a CombatState,
    player_id: Option<&'a str>,
) -> impl Iterator<Item = (&'a CombatEnemy, &'a EnemyDefinition)> + 'a {
    combat.enemies.iter().filter_map(move |enemy| {
        if enemy.is_defeated || enemy.is_summoner_hidden {
            return None;
        }
        if player_id.is_some_and(|id| !player_faces_enemy(combat, id, enemy)) {
            return None;
        }
        let def = enemy_definition(enemy)?;
        Some((enemy, def))
    })
}

struct EnemyModifiers<'a> {
    def: &'a EnemyDefinition,
    enemy_id: &'a str,
    modifiers: &'a [ActiveModifier],
    player_id: Option<&'a PlayerId>,
}

impl<'a> EnemyModifiers<'a> {
    fn new(
        def: &'a EnemyDefinition,
        enemy_id: &'a str,
        modifiers: &'a [ActiveModifier],
        player_id: Option<&'a PlayerId>,
    ) -> Self {
        Self {
            def,
            enemy_id,
            modifiers,
            player_id,
        }
    }

    fn applicable(&self) -> impl Iterator<Item = &'a ActiveModifier> {
        crate::modifiers::modifiers_for(
            self.modifiers,
            crate::modifiers::ModifierTarget::Enemy {
                enemy_instance_id: self.enemy_id,
                acting_player_id: self.player_id,
            },
        )
    }

    fn nullifiers(&self, ability: EnemyAbilityType) -> impl Iterator<Item = &'a ActiveModifier> {
        let immune = has_ability(self.def, EnemyAbilityType::ArcaneImmunity);
        self.applicable().filter(move |modifier| {
            matches!(
                modifier.effect,
                ModifierEffect::AbilityNullifier {
                    ability: target, ignore_arcane_immunity,
                } if target.is_none_or(|target| target == ability)
                    && (ignore_arcane_immunity || !immune)
            )
        })
    }

    fn keeps_granted_ability(&self, ability: EnemyAbilityType) -> bool {
        // Know Your Prey strips printed abilities. Other effects may remove
        // fortification or offensive abilities granted by the site.
        self.nullifiers(ability).all(|modifier| {
            matches!(
                &modifier.source,
                ModifierSource::Skill { skill_id, .. }
                    if skill_id.as_str() == mk_data::skills::SKILL_WOLFHAWK_KNOW_YOUR_PREY
            )
        })
    }

    fn attack_has_ability_with_cities(
        &self,
        attack_index: usize,
        ability: EnemyAbilityType,
        city_colors: [Option<BasicManaColor>; 2],
    ) -> bool {
        let (damage, printed_element, _) = get_enemy_attack_info(self.def, attack_index);
        let printed = has_ability(self.def, ability)
            || self
                .def
                .attacks
                .and_then(|attacks| attacks.get(attack_index))
                .is_some_and(|attack| attack.ability == Some(ability));
        let city_grants = damage > 0
            && printed_element == Element::Physical
            && city_colors.into_iter().any(|city_color| {
                matches!(
                    (city_color, ability),
                    (Some(BasicManaColor::Red), EnemyAbilityType::Brutal)
                        | (Some(BasicManaColor::Green), EnemyAbilityType::Poison)
                )
            });
        (printed && self.nullifiers(ability).next().is_none())
            || (city_grants && self.keeps_granted_ability(ability))
    }
}

/// Check whether an enemy's `ability` is suppressed by an applicable `AbilityNullifier`.
pub(crate) fn is_enemy_ability_nullified(
    def: &EnemyDefinition,
    enemy_id: &str,
    player_id: Option<&PlayerId>,
    ability: EnemyAbilityType,
    modifiers: &[ActiveModifier],
) -> bool {
    EnemyModifiers::new(def, enemy_id, modifiers, player_id)
        .nullifiers(ability)
        .next()
        .is_some()
}

/// Check whether an enemy effectively has `ability` (either printed on `def` or
/// granted by an applicable `GrantEnemyAbility` modifier, and not suppressed by an
/// applicable `AbilityNullifier` modifier).
pub fn effective_enemy_has_ability(
    def: &EnemyDefinition,
    enemy_id: &str,
    player_id: Option<&PlayerId>,
    ability: EnemyAbilityType,
    modifiers: &[ActiveModifier],
) -> bool {
    let effects = EnemyModifiers::new(def, enemy_id, modifiers, player_id);
    effects.nullifiers(ability).next().is_none()
        && (has_ability(def, ability)
            || effects.applicable().any(|m| {
                matches!(m.effect, ModifierEffect::GrantEnemyAbility { ability: a } if a == ability)
            }))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct DamageAssignmentOptions {
    pub hero_allowed: bool,
    pub eligible_unit_ids: Vec<UnitInstanceId>,
    pub forced_unit_id: Option<UnitInstanceId>,
}

/// Base unit eligibility for absorbing combat damage: Ready or Spent, unwounded,
/// and has not already absorbed non-wounding damage this combat (via resistance or Banner of Fortitude).
pub(crate) fn unit_is_healthy_for_damage(unit: &PlayerUnit) -> bool {
    matches!(unit.state, UnitState::Ready | UnitState::Spent)
        && !unit.wounded
        && !unit.used_resistance_this_combat
}

/// Whether `unit_instance_id` is allowed to participate in `combat`.
///
/// Normally gated by `combat.units_allowed` (false in Dungeons, Tombs, and
/// burning monasteries), except a unit bound to Norowas's Bonds of Loyalty
/// slot may always participate.
///
/// In a Maze or Labyrinth (`CombatContext::MazeOrLabyrinth` or when
/// `allowed_unit_instance_id` is set), only the single chosen unit may be used
/// (and if no unit was chosen, no unit — including Bonds of Loyalty — may be used).
pub fn is_unit_allowed_in_combat(
    combat: &CombatState,
    player: &PlayerState,
    unit_instance_id: &str,
) -> bool {
    if combat.allowed_unit_instance_id.is_some()
        || combat.combat_context == CombatContext::MazeOrLabyrinth
    {
        return combat.units_allowed
            && combat
                .allowed_unit_instance_id
                .as_ref()
                .is_some_and(|id| id.as_str() == unit_instance_id);
    }
    combat.units_allowed
        || player
            .bonds_of_loyalty_unit_instance_id
            .as_ref()
            .is_some_and(|id| id.as_str() == unit_instance_id)
}

/// Returns true when `RuleOverride::UnitsCannotAbsorbDamage` applies to `player_id`.
pub(crate) fn units_cannot_absorb_damage(
    modifiers: &[ActiveModifier],
    player_id: &PlayerId,
) -> bool {
    crate::modifiers::modifiers_for(modifiers, crate::modifiers::ModifierTarget::Player(player_id))
        .any(|m| {
            matches!(
                m.effect,
                ModifierEffect::RuleOverride {
                    rule: mk_types::modifier::RuleOverride::UnitsCannotAbsorbDamage,
                }
            )
        })
}

fn unit_can_absorb_damage(
    combat: &CombatState,
    player: &PlayerState,
    unit: &PlayerUnit,
    modifiers: &[ActiveModifier],
) -> bool {
    !units_cannot_absorb_damage(modifiers, &player.id)
        && is_unit_allowed_in_combat(combat, player, unit.instance_id.as_str())
        && unit_is_healthy_for_damage(unit)
        && (!mk_data::units::requires_damage_influence_payment(unit.unit_id.as_str())
            || combat.has_paid_thugs_damage_influence(&player.id, &unit.instance_id))
}

/// Returns true if the current combat is an assault (fortified site assault,
/// cooperative city assault, or assaulting another player's Keep).
/// Destroyed cities (Lost Relic ruins) are unfortified and never count as assaults.
pub(crate) fn is_assault_combat(combat: &CombatState) -> bool {
    if combat.combat_context == CombatContext::DestroyedCity {
        return false;
    }
    combat.is_at_fortified_site
        || combat.assault_origin.is_some()
        || matches!(
            combat.combat_context,
            CombatContext::CooperativeAssault | CombatContext::OtherPlayerFortifiedSite
        )
}

/// Returns true if activating `unit_id` in `combat` requires the Heroes 2-Influence assault payment.
pub(crate) fn unit_requires_heroes_assault_payment(combat: &CombatState, unit_id: &str) -> bool {
    is_assault_combat(combat) && mk_data::units::requires_assault_influence_payment(unit_id)
}

/// Validate whether `player_idx` may pay 2 Influence for a Heroes unit assault activation.
///
/// Shared between `enumerate_heroes_assault_payment` and `apply_pay_heroes_assault_influence`.
pub(crate) fn validate_pay_heroes_assault_influence(
    state: &GameState,
    player_idx: usize,
) -> Result<(), &'static str> {
    let combat = state
        .combat
        .as_deref()
        .ok_or("PayHeroesAssaultInfluence: no combat")?;
    if !crate::legal_actions::is_active_player(state, player_idx) {
        return Err("PayHeroesAssaultInfluence: not active player");
    }
    if !is_assault_combat(combat) {
        return Err("PayHeroesAssaultInfluence: combat is not an assault");
    }
    let player = &state.players[player_idx];
    if !combat.units_allowed
        && !player
            .units
            .iter()
            .any(|unit| is_unit_allowed_in_combat(combat, player, unit.instance_id.as_str()))
    {
        return Err("PayHeroesAssaultInfluence: units are not allowed in this combat");
    }
    if combat.phase == CombatPhase::AssignDamage {
        return Err("PayHeroesAssaultInfluence: cannot pay during AssignDamage phase");
    }
    if combat.paid_heroes_assault_influence {
        return Err("PayHeroesAssaultInfluence: already paid for pending Heroes activation");
    }

    if player.influence_points < mk_data::units::HEROES_ASSAULT_INFLUENCE_COST {
        return Err("PayHeroesAssaultInfluence: need 2 influence");
    }

    let has_activatable_heroes = player.units.iter().any(|unit| {
        is_unit_allowed_in_combat(combat, player, unit.instance_id.as_str())
            && unit.state == UnitState::Ready
            && !unit.wounded
            && mk_data::units::requires_assault_influence_payment(unit.unit_id.as_str())
            && mk_data::units::get_unit(unit.unit_id.as_str()).is_some_and(|def| {
                def.abilities.iter().any(|slot| {
                    crate::legal_actions::units::ability_is_playable_in_combat(
                        state, player_idx, combat, slot,
                    )
                })
            })
    });
    if !has_activatable_heroes
        && !crate::effect_queue::call_to_arms::can_borrow_heroes_after_assault_payment(
            state, player_idx,
        )
    {
        return Err("PayHeroesAssaultInfluence: no eligible Heroes unit can activate in this phase");
    }

    Ok(())
}

fn thugs_unit_can_absorb_pending_attack(
    state: &GameState,
    combat: &CombatState,
    player: &PlayerState,
    unit: &PlayerUnit,
) -> Result<(), &'static str> {
    if units_cannot_absorb_damage(&state.active_modifiers, &player.id) {
        return Err("PayThugsDamageInfluence: units cannot absorb damage");
    }
    if !is_unit_allowed_in_combat(combat, player, unit.instance_id.as_str()) {
        return Err("PayThugsDamageInfluence: units are not allowed in this combat");
    }
    if !mk_data::units::requires_damage_influence_payment(unit.unit_id.as_str()) {
        return Err("PayThugsDamageInfluence: unit is not Thugs");
    }
    if !unit_is_healthy_for_damage(unit) {
        return Err("PayThugsDamageInfluence: unit cannot absorb damage");
    }
    if combat.has_paid_thugs_damage_influence(&player.id, &unit.instance_id) {
        return Err("PayThugsDamageInfluence: already paid for this Thugs unit");
    }

    let can_absorb_pending_attack =
        unassigned_attacks(combat, &player.id, &state.active_modifiers).any(
            |(enemy_index, _attack_index, attack)| {
                let enemy = &combat.enemies[enemy_index];
                let redirected_elsewhere = combat
                    .damage_redirects
                    .get(enemy.instance_id.as_str())
                    .is_some_and(|redirected_id| {
                        redirected_id.as_str() != unit.instance_id.as_str()
                            && player
                                .units
                                .iter()
                                .find(|other| other.instance_id.as_str() == redirected_id.as_str())
                                .is_some_and(|other| {
                                    unit_can_absorb_damage(
                                        combat,
                                        player,
                                        other,
                                        &state.active_modifiers,
                                    )
                                })
                    });
                !redirected_elsewhere
                    && attack.allows_unit_assignment(combat, enemy, &unit.instance_id)
            },
        );
    if !can_absorb_pending_attack {
        return Err(
            "PayThugsDamageInfluence: no unassigned enemy attack can be assigned to this Thugs unit",
        );
    }

    Ok(())
}

/// Returns true if `player_idx` can afford and validly pay 2 Influence for at least one
/// unpaid Thugs unit to absorb a pending unassigned attack (used during Block → AssignDamage).
pub(crate) fn has_payable_thugs_for_pending_damage(state: &GameState, player_idx: usize) -> bool {
    let Some(combat) = state.combat.as_deref() else {
        return false;
    };
    let player = &state.players[player_idx];
    if player.influence_points < mk_data::units::THUGS_DAMAGE_INFLUENCE_COST {
        return false;
    }
    player
        .units
        .iter()
        .any(|unit| thugs_unit_can_absorb_pending_attack(state, combat, player, unit).is_ok())
}

/// Validate whether `player_idx` may pay 2 Influence to allow `unit_instance_id` (Thugs)
/// to absorb combat damage in the AssignDamage phase.
///
/// Shared between `enumerate_thugs_damage_payment` and `apply_pay_thugs_damage_influence`.
pub(crate) fn validate_pay_thugs_damage_influence(
    state: &GameState,
    player_idx: usize,
    unit_instance_id: &UnitInstanceId,
) -> Result<(), &'static str> {
    let combat = state
        .combat
        .as_deref()
        .ok_or("PayThugsDamageInfluence: no combat")?;
    if combat.phase != CombatPhase::AssignDamage {
        return Err("PayThugsDamageInfluence: only allowed in AssignDamage phase");
    }

    if !crate::legal_actions::is_active_player(state, player_idx) {
        return Err("PayThugsDamageInfluence: not active player");
    }

    let player = &state.players[player_idx];
    if player.influence_points < mk_data::units::THUGS_DAMAGE_INFLUENCE_COST {
        return Err("PayThugsDamageInfluence: need 2 influence");
    }

    let unit = player
        .units
        .iter()
        .find(|u| u.instance_id == *unit_instance_id)
        .ok_or("PayThugsDamageInfluence: unit not found on player")?;

    thugs_unit_can_absorb_pending_attack(state, combat, player, unit)
}

/// Shared damage assignment legality for an unblocked enemy attack.
///
/// When an enemy has an active Taunt redirect (`combat.damage_redirects`) whose
/// target unit exists on the defending player and can absorb damage, that unit
/// is the sole legal target (overriding Assassination and excluding the hero
/// and other units). Otherwise, falls back to normal hero + eligible-unit rules.
pub(crate) fn damage_assignment_options(
    combat: &CombatState,
    player: &PlayerState,
    enemy: &CombatEnemy,
    attack: &EffectiveEnemyAttack,
    modifiers: &[ActiveModifier],
) -> DamageAssignmentOptions {
    if !enemy.is_volkare() {
        if let Some(redirected_unit) = combat
            .damage_redirects
            .get(enemy.instance_id.as_str())
            .and_then(|redirected_id| {
                player
                    .units
                    .iter()
                    .find(|unit| unit.instance_id.as_str() == redirected_id.as_str())
            })
            .filter(|unit| unit_can_absorb_damage(combat, player, unit, modifiers))
        {
            return DamageAssignmentOptions {
                hero_allowed: false,
                eligible_unit_ids: vec![redirected_unit.instance_id.clone()],
                forced_unit_id: Some(redirected_unit.instance_id.clone()),
            };
        }
    }

    let eligible_unit_ids = player
        .units
        .iter()
        .filter(|unit| {
            unit_can_absorb_damage(combat, player, unit, modifiers)
                && attack.allows_unit_assignment(combat, enemy, &unit.instance_id)
        })
        .map(|unit| unit.instance_id.clone())
        .collect();

    DamageAssignmentOptions {
        hero_allowed: true,
        eligible_unit_ids,
        forced_unit_id: None,
    }
}

pub struct EffectiveEnemyAttack {
    pub damage: u32,
    pub reduced_to_zero: bool,
    pub absorbed_damage: u32,
    pub element: Element,
    pub is_swift: bool,
    pub is_poison: bool,
    pub is_paralyze: bool,
    is_assassination: bool,
    pub is_brutal: bool,
    is_vampiric: bool,
}

impl EffectiveEnemyAttack {
    #[cfg(test)]
    pub(crate) fn for_test(
        damage: u32,
        element: Element,
        is_poison: bool,
        is_paralyze: bool,
        is_vampiric: bool,
    ) -> Self {
        Self {
            damage,
            reduced_to_zero: false,
            absorbed_damage: 0,
            element,
            is_swift: false,
            is_poison,
            is_paralyze,
            is_assassination: false,
            is_brutal: false,
            is_vampiric,
        }
    }

    pub(crate) fn allows_unit_assignment(
        &self,
        combat: &CombatState,
        enemy: &CombatEnemy,
        unit_id: &UnitInstanceId,
    ) -> bool {
        !self.is_assassination
            || (!enemy.is_volkare()
                && combat
                    .damage_redirects
                    .get(enemy.instance_id.as_str())
                    .is_some_and(|redirected| redirected == unit_id.as_str()))
    }

    pub fn damage_to_target(&self) -> u32 {
        if self.is_brutal {
            self.damage * 2
        } else {
            self.damage
        }
    }

    pub fn remaining_damage(&self) -> u32 {
        self.damage_to_target().saturating_sub(self.absorbed_damage)
    }

    pub(crate) fn vampiric_growth(&self, wounds: u32) -> u32 {
        wounds * u32::from(self.is_vampiric)
    }
}

fn recorded_absorbed_damage(
    combat: &CombatState,
    enemy: &CombatEnemy,
    attack_index: usize,
) -> u32 {
    combat
        .attack_damage_absorbed
        .get(enemy.instance_id.as_str())
        .and_then(|attacks| attacks.get(&attack_index))
        .copied()
        .unwrap_or(0)
}

pub fn effective_enemy_attack(
    combat: &CombatState,
    enemy: &CombatEnemy,
    def: &EnemyDefinition,
    attack_index: usize,
    modifiers: &[ActiveModifier],
    player_id: &PlayerId,
) -> EffectiveEnemyAttack {
    // General Volkare's stronger Arcane Immunity ignores all attack stat modifiers,
    // element conversions, ability nullifiers (even `ignore_arcane_immunity: true`),
    // and Cumbersome reductions.
    if enemy.is_volkare() {
        let (damage, element, is_swift) = get_enemy_attack_info(def, attack_index);
        return EffectiveEnemyAttack {
            damage,
            reduced_to_zero: false,
            absorbed_damage: recorded_absorbed_damage(combat, enemy, attack_index),
            element,
            is_swift,
            is_poison: has_ability(def, EnemyAbilityType::Poison),
            is_paralyze: has_ability(def, EnemyAbilityType::Paralyze),
            is_assassination: has_ability(def, EnemyAbilityType::Assassination),
            is_brutal: has_ability(def, EnemyAbilityType::Brutal),
            is_vampiric: has_ability(def, EnemyAbilityType::Vampiric),
        };
    }
    let city_colors = effective_city_colors_for_enemy(combat, enemy);
    let (printed_damage, printed_element, _) =
        get_enemy_attack_info_with_cities(def, attack_index, city_colors);
    let base_damage = printed_damage + interactive_combat_attack_bonus(combat, enemy);
    let effects = EnemyModifiers::new(def, enemy.instance_id.as_str(), modifiers, Some(player_id));
    let element = if has_ability(def, EnemyAbilityType::ArcaneImmunity) {
        printed_element
    } else {
        effects
            .applicable()
            .fold(printed_element, |element, modifier| match modifier.effect {
                ModifierEffect::ConvertAttackElement {
                    from_element,
                    to_element,
                    attack_index: target_index,
                } if from_element == element
                    && target_index.map_or_else(
                        || {
                            (0..attack_index)
                                .all(|index| get_enemy_attack_info(def, index).1 != from_element)
                        },
                        |index| index == attack_index,
                    ) =>
                {
                    to_element
                }
                _ => element,
            })
    };
    let has_ability =
        |ability| effects.attack_has_ability_with_cities(attack_index, ability, city_colors);
    let (change, minimum) = get_enemy_attack_modifier_for_player(
        modifiers,
        enemy,
        attack_index,
        Some(player_id),
    );
    let modified_damage = if change != 0 {
        (base_damage as i32 + change).max(minimum as i32) as u32
    } else {
        base_damage
    };
    let id = enemy.instance_id.as_str();
    let mut reduction = combat
        .cumbersome_attack_reductions
        .get(id)
        .and_then(|attacks| attacks.get(&attack_index))
        .copied()
        .unwrap_or(0);
    if let Some(&legacy_total) = combat.cumbersome_reductions.get(id) {
        // Distribute old aggregate totals in attack order using the printed strengths.
        let earlier_damage = (0..attack_index)
            .map(|index| get_enemy_attack_info_with_cities(def, index, city_colors).0)
            .sum();
        reduction =
            reduction.saturating_add(legacy_total.saturating_sub(earlier_damage).min(base_damage));
    }
    let damage = modified_damage.saturating_sub(reduction);
    let absorbed_damage = recorded_absorbed_damage(combat, enemy, attack_index);
    EffectiveEnemyAttack {
        damage,
        reduced_to_zero: damage == 0 && modified_damage.max(base_damage) > 0,
        absorbed_damage,
        element,
        is_swift: has_ability(EnemyAbilityType::Swift),
        is_poison: has_ability(EnemyAbilityType::Poison),
        is_paralyze: has_ability(EnemyAbilityType::Paralyze),
        is_assassination: has_ability(EnemyAbilityType::Assassination),
        is_brutal: has_ability(EnemyAbilityType::Brutal),
        is_vampiric: has_ability(EnemyAbilityType::Vampiric),
    }
}

/// The enemy-level Spend Move action reduces the first remaining attack.
pub(crate) fn next_cumbersome_attack(
    combat: &CombatState,
    enemy: &CombatEnemy,
    modifiers: &[ActiveModifier],
    player_id: &PlayerId,
) -> Option<usize> {
    if enemy.is_volkare() {
        return None;
    }
    let def = enemy_definition(enemy)?;
    if !effective_enemy_has_ability(
        def,
        enemy.instance_id.as_str(),
        Some(player_id),
        EnemyAbilityType::Cumbersome,
        modifiers,
    ) {
        return None;
    }
    (0..attack_count(def)).find(|&index| {
        !attack_is_prevented(enemy, index)
            && effective_enemy_attack(combat, enemy, def, index, modifiers, player_id).damage > 0
    })
}

/// Shared Dueling target eligibility: assigned to `player_id`, alive, not Volkare, and attacks not skipped.
pub(crate) fn is_eligible_dueling_target(
    combat: &CombatState,
    enemy: &CombatEnemy,
    player_id: &PlayerId,
    modifiers: &[ActiveModifier],
) -> bool {
    !enemy.is_defeated
        && is_targetable_by_player_effects(enemy)
        && player_faces_enemy(combat, player_id.as_str(), enemy)
        && !is_enemy_attacks_skipped_for_player(modifiers, enemy.instance_id.as_str(), Some(player_id))
}

/// Check whether any undefeated enemy in `combat` faced by `player_id` effectively
/// has the Cumbersome ability (not nullified for `player_id`).
pub(crate) fn has_cumbersome_enemy_in_combat(
    combat: &CombatState,
    modifiers: &[ActiveModifier],
    player_id: &PlayerId,
) -> bool {
    combat.enemies.iter().any(|enemy| {
        if enemy.is_defeated
            || !is_targetable_by_player_effects(enemy)
            || !player_faces_enemy(combat, player_id.as_str(), enemy)
        {
            return false;
        }
        let Some(def) = enemy_definition(enemy) else {
            return false;
        };
        effective_enemy_has_ability(
            def,
            enemy.instance_id.as_str(),
            Some(player_id),
            EnemyAbilityType::Cumbersome,
            modifiers,
        )
    })
}

pub fn can_attack_player(
    combat: &CombatState,
    enemy: &CombatEnemy,
    player_id: &PlayerId,
    modifiers: &[ActiveModifier],
) -> bool {
    !enemy.is_defeated
        && !enemy.is_summoner_hidden
        && player_faces_enemy(combat, player_id.as_str(), enemy)
        && (!is_targetable_by_player_effects(enemy)
            || !is_enemy_attacks_skipped_for_player(
                modifiers,
                enemy.instance_id.as_str(),
                Some(player_id),
            ))
}

pub(crate) fn attack_is_prevented(enemy: &CombatEnemy, index: usize) -> bool {
    enemy.attack_is_prevented(index)
}

/// Whether `attack_index` still needs damage assigned (not blocked, cancelled, or fully assigned).
pub(crate) fn attack_awaits_assignment(enemy: &CombatEnemy, attack_index: usize) -> bool {
    enemy.attack_awaits_assignment(attack_index)
}

/// Unassigned damage left on `attack_index` for `player_id`.
///
/// Zero when the enemy cannot attack the player (defeated, hidden, not faced, skipped) or the
/// attack no longer awaits assignment. Built from the same predicates as [`unassigned_attacks`]
/// and the `AssignDamageTo*` validator, so the client projection cannot diverge from either.
pub(crate) fn unassigned_attack_damage(
    combat: &CombatState,
    enemy: &CombatEnemy,
    attack_index: usize,
    attack: &EffectiveEnemyAttack,
    player_id: &PlayerId,
    modifiers: &[ActiveModifier],
) -> u32 {
    if can_attack_player(combat, enemy, player_id, modifiers)
        && attack_awaits_assignment(enemy, attack_index)
    {
        attack.remaining_damage()
    } else {
        0
    }
}

/// Remaining attacks in damage-assignment order for the acting player.
pub(crate) fn unassigned_attacks<'a>(
    combat: &'a CombatState,
    player_id: &'a PlayerId,
    modifiers: &'a [ActiveModifier],
) -> impl Iterator<Item = (usize, usize, EffectiveEnemyAttack)> + 'a {
    combat
        .enemies
        .iter()
        .enumerate()
        .filter(move |(_, enemy)| can_attack_player(combat, enemy, player_id, modifiers))
        .flat_map(move |(enemy_index, enemy)| {
            enemy_definition(enemy)
                .into_iter()
                .flat_map(move |def| {
                    (0..attack_count(def)).filter_map(move |attack_index| {
                        if !attack_awaits_assignment(enemy, attack_index) {
                            return None;
                        }
                        let attack =
                            effective_enemy_attack(combat, enemy, def, attack_index, modifiers, player_id);
                        (attack.remaining_damage() > 0).then_some((enemy_index, attack_index, attack))
                    })
                })
        })
}

fn find_locked_unassigned_attack_pos(
    combat: &CombatState,
    pending: &[(usize, usize, EffectiveEnemyAttack)],
) -> Option<usize> {
    pending
        .iter()
        .position(|(_, _, attack)| attack.absorbed_damage > 0)
        .or_else(|| {
            pending.iter().position(|(enemy_index, _, _)| {
                combat
                    .enemies
                    .get(*enemy_index)
                    .is_some_and(|enemy| enemy.attacks_damage_assigned.iter().any(|&a| a))
            })
        })
}

/// First unassigned attack that must be finished before starting another attack.
///
/// Per rulebook Assign Damage §1b ("one by one"), enforces:
/// 1. Any pending unassigned attack with partial unit absorption (`absorbed_damage > 0`).
/// 2. Any pending unassigned attack on a multi-attack enemy that already had another
///    attack assigned damage.
pub(crate) fn locked_unassigned_attack(
    combat: &CombatState,
    player_id: &PlayerId,
    modifiers: &[ActiveModifier],
) -> Option<(usize, usize, EffectiveEnemyAttack)> {
    let mut pending: Vec<_> = unassigned_attacks(combat, player_id, modifiers).collect();
    find_locked_unassigned_attack_pos(combat, &pending).map(|pos| pending.swap_remove(pos))
}

fn is_damage_order_sensitive(
    combat: &CombatState,
    player: &PlayerState,
    pending: &[(usize, usize, EffectiveEnemyAttack)],
    modifiers: &[ActiveModifier],
) -> bool {
    if player.armor == 0 {
        return false;
    }
    if player.flags.contains(PlayerFlags::WOUND_IMMUNITY_ACTIVE)
        || find_ignore_next_wound_modifier(modifiers, &player.id).is_some()
    {
        return true;
    }

    let mut has_rush_of_adrenaline = false;
    for modifier in crate::modifiers::modifiers_for(
        modifiers,
        crate::modifiers::ModifierTarget::Player(&player.id),
    ) {
        match &modifier.effect {
            ModifierEffect::HeroDamageReduction { amount, elements } if *amount > 0 => {
                // `pending` is emitted in ascending `enemy_index` order.
                let matching_enemies = pending
                    .iter()
                    .filter(|(_, _, attack)| elements.contains(&attack.element))
                    .map(|(enemy_idx, _, _)| *enemy_idx)
                    .fold((None, 0usize), |(prev, count), enemy_idx| {
                        if prev == Some(enemy_idx) {
                            (prev, count)
                        } else {
                            (Some(enemy_idx), count + 1)
                        }
                    })
                    .1;
                if matching_enemies >= 2 {
                    return true;
                }
            }
            ModifierEffect::RushOfAdrenalineActive { .. } => {
                has_rush_of_adrenaline = true;
            }
            _ => {}
        }
    }

    if has_rush_of_adrenaline {
        if pending.iter().any(|(_, _, attack)| attack.is_paralyze) {
            return true;
        }
        if !player.flags.contains(PlayerFlags::KNOCKED_OUT) {
            let prior = combat.wounds_to_hand_for_player(&player.id);
            let potential_hand_wounds = pending.iter().fold(0u32, |acc, (_, _, attack)| {
                acc.saturating_add(attack.remaining_damage().div_ceil(player.armor))
            });
            if is_knockout_triggered(
                prior.saturating_add(potential_hand_wounds),
                printed_hand_limit(player),
            ) {
                return true;
            }
        }
    }

    false
}

/// Unassigned attacks currently selectable for damage assignment.
///
/// Enforces the single-attack carryover and in-progress multi-attack enemy locks.
/// Otherwise returns the first unassigned attack of each distinct enemy when
/// enemy order can affect hero wounds or hand state, or only the first
/// unassigned attack when order is commutative.
pub(crate) fn selectable_unassigned_attacks(
    combat: &CombatState,
    player: &PlayerState,
    modifiers: &[ActiveModifier],
) -> Vec<(usize, usize, EffectiveEnemyAttack)> {
    let mut pending: Vec<_> = unassigned_attacks(combat, &player.id, modifiers).collect();
    if pending.is_empty() {
        return pending;
    }
    if let Some(pos) = find_locked_unassigned_attack_pos(combat, &pending) {
        return vec![pending.swap_remove(pos)];
    }

    let order_sensitive = is_damage_order_sensitive(combat, player, &pending, modifiers);
    let mut first_per_enemy = Vec::with_capacity(pending.len());
    let mut last_enemy_index = None;
    for entry in pending {
        if last_enemy_index != Some(entry.0) {
            last_enemy_index = Some(entry.0);
            first_per_enemy.push(entry);
        }
    }
    if first_per_enemy.len() < 2 || !order_sensitive {
        first_per_enemy.truncate(1);
    }
    first_per_enemy
}

/// Check whether an enemy still has `resist` after active resistance-removal modifiers for `player_id`.
pub fn enemy_has_resistance(
    modifiers: &[ActiveModifier],
    enemy: &CombatEnemy,
    resist: ResistanceElement,
    player_id: Option<&PlayerId>,
) -> bool {
    enemy_definition(enemy).is_some_and(|def| {
        def.resistances.contains(&resist)
            && !modifiers.iter().any(|modifier| {
                resistance_removed(modifier, &enemy.instance_id, resist, player_id)
            })
    })
}

fn resistance_removed(
    modifier: &ActiveModifier,
    instance_id: &CombatInstanceId,
    resist: ResistanceElement,
    player_id: Option<&PlayerId>,
) -> bool {
    let in_scope = crate::modifiers::modifier_applies_to_enemy(
        modifier,
        instance_id.as_str(),
        player_id,
    ) || player_id.is_some_and(|pid| {
        matches!(modifier.scope, ModifierScope::SelfScope)
            && crate::modifiers::modifier_applies_to_player(modifier, pid)
    });
    in_scope
        && match modifier.effect {
            ModifierEffect::RemoveResistances => true,
            ModifierEffect::RemovePhysicalResistance => resist == ResistanceElement::Physical,
            ModifierEffect::RemoveFireResistance => resist == ResistanceElement::Fire,
            ModifierEffect::RemoveIceResistance => resist == ResistanceElement::Ice,
            _ => false,
        }
}

/// Check if enemy has DefeatIfBlocked modifier.
pub fn has_defeat_if_blocked(modifiers: &[ActiveModifier], enemy_id: &str) -> bool {
    has_defeat_if_blocked_for_player(modifiers, enemy_id, None)
}

/// Check if enemy has DefeatIfBlocked modifier for an optional acting player.
pub(crate) fn has_defeat_if_blocked_for_player(
    modifiers: &[ActiveModifier],
    enemy_id: &str,
    player_id: Option<&PlayerId>,
) -> bool {
    crate::modifiers::modifiers_for(
        modifiers,
        crate::modifiers::ModifierTarget::Enemy {
            enemy_instance_id: enemy_id,
            acting_player_id: player_id,
        },
    )
    .any(|m| matches!(&m.effect, ModifierEffect::DefeatIfBlocked))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Fortification {
    None,
    Single,
    Double,
    Triple,
}

impl Fortification {
    pub(crate) fn allows(&self, attack_type: CombatType) -> bool {
        match attack_type {
            CombatType::Melee => true,
            CombatType::Siege => matches!(self, Self::None | Self::Single),
            CombatType::Ranged => *self == Self::None,
        }
    }
}

pub(crate) fn enemy_fortification(
    combat: &CombatState,
    enemy: &CombatEnemy,
    def: &EnemyDefinition,
    modifiers: &[ActiveModifier],
    player_id: Option<&PlayerId>,
) -> Fortification {
    let effects = EnemyModifiers::new(def, enemy.instance_id.as_str(), modifiers, player_id);
    let printed = has_ability(def, EnemyAbilityType::Fortified)
        && effects.nullifiers(EnemyAbilityType::Fortified).next().is_none();
    let ignore_site = player_id.is_some_and(|pid| {
        crate::modifiers::modifiers_for(modifiers, crate::modifiers::ModifierTarget::Player(pid))
            .any(|m| {
                matches!(
                    m.effect,
                    ModifierEffect::RuleOverride {
                        rule: mk_types::modifier::RuleOverride::IgnoreFortification,
                    }
                )
            })
    });
    // Only the garrison (or Volkare's troops in Volkare combat) benefits from site/wall
    // fortification; provoked rampaging enemies (`is_required_for_conquest == false`) stay
    // unfortified. Direct non-Volkare encounters without assault provenance apply to all.
    let applies_to_enemy = if combat.is_volkare_combat() {
        enemy.is_required_for_conquest
    } else {
        combat.assault_origin.is_none() || enemy.is_required_for_conquest
    };
    let can_gain_positional = !ignore_site
        && !has_ability(def, EnemyAbilityType::Unfortified)
        && effects.keeps_granted_ability(EnemyAbilityType::Fortified);
    let site = combat.is_at_fortified_site && applies_to_enemy && can_gain_positional;
    let wall = if !combat.wall_fortified_enemy_ids.is_empty() {
        combat.wall_fortified_enemy_ids.contains(&enemy.instance_id) && can_gain_positional
    } else {
        combat.is_wall_fortified && applies_to_enemy && can_gain_positional
    };
    match u8::from(printed) + u8::from(site) + u8::from(wall) {
        0 => Fortification::None,
        1 => Fortification::Single,
        2 => Fortification::Double,
        _ => Fortification::Triple,
    }
}

// =============================================================================
// Tests
// =============================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use mk_data::enemies::{
        ENEMY_CORRUPTED_PRIESTS, ENEMY_CURSED_HAGS, ENEMY_ELVEN_PROTECTORS, ENEMY_FIRE_MAGES,
        ENEMY_GIBBERING_GHOULS, ENEMY_ICE_MAGES, ENEMY_IRONCLADS, ENEMY_ORC_STONETHROWERS,
        ENEMY_ORC_SUMMONERS, ENEMY_ORC_TRACKER, ENEMY_PROWLERS, ENEMY_SKELETAL_WARRIORS,
        ENEMY_WOLF_RIDERS, get_enemy,
    };
    use mk_types::ids::EnemyId;
    use mk_types::state::CombatEnemyOrigin;

    // ---- is_attack_resisted ----

    #[test]
    fn is_attack_resisted_physical() {
        assert!(is_attack_resisted(
            Element::Physical,
            &[ResistanceElement::Physical]
        ));
        assert!(!is_attack_resisted(
            Element::Physical,
            &[ResistanceElement::Fire]
        ));
        assert!(!is_attack_resisted(Element::Physical, &[]));
    }

    #[test]
    fn is_attack_resisted_fire() {
        assert!(is_attack_resisted(
            Element::Fire,
            &[ResistanceElement::Fire]
        ));
        assert!(!is_attack_resisted(
            Element::Fire,
            &[ResistanceElement::Physical]
        ));
    }

    #[test]
    fn is_attack_resisted_cold_fire_needs_both() {
        // ColdFire resisted only when BOTH Fire AND Ice resistance present
        assert!(is_attack_resisted(
            Element::ColdFire,
            &[ResistanceElement::Fire, ResistanceElement::Ice]
        ));
        assert!(!is_attack_resisted(
            Element::ColdFire,
            &[ResistanceElement::Fire]
        ));
        assert!(!is_attack_resisted(
            Element::ColdFire,
            &[ResistanceElement::Ice]
        ));
        assert!(!is_attack_resisted(Element::ColdFire, &[]));
    }

    #[test]
    fn is_attack_resisted_ice() {
        assert!(is_attack_resisted(
            Element::Ice,
            &[ResistanceElement::Ice]
        ));
        assert!(!is_attack_resisted(
            Element::Ice,
            &[ResistanceElement::Fire]
        ));
    }

    // ---- calculate_effective_attack ----

    #[test]
    fn effective_attack_no_resistance() {
        let elements = ElementalValues {
            physical: 5,
            fire: 3,
            ice: 0,
            cold_fire: 0,
        };
        assert_eq!(calculate_effective_attack(&elements, &[]), 8);
    }

    #[test]
    fn effective_attack_partial_resistance() {
        let elements = ElementalValues {
            physical: 6,
            fire: 4,
            ice: 0,
            cold_fire: 0,
        };
        // Physical resisted: 6/2=3, Fire not resisted: 4. Total = 7
        assert_eq!(
            calculate_effective_attack(&elements, &[ResistanceElement::Physical]),
            7
        );
    }

    #[test]
    fn effective_attack_mixed_elements() {
        let elements = ElementalValues {
            physical: 3,
            fire: 2,
            ice: 4,
            cold_fire: 1,
        };
        // Physical contributes 3. Fire, Ice and Cold Fire contribute (2 + 4 + 1) / 2.
        assert_eq!(
            calculate_effective_attack(
                &elements,
                &[ResistanceElement::Fire, ResistanceElement::Ice]
            ),
            6
        );
    }

    // ---- is_block_efficient ----

    #[test]
    fn block_efficient_vs_physical() {
        // All block types efficient vs physical
        assert!(is_block_efficient(Element::Physical, Element::Physical));
        assert!(is_block_efficient(Element::Fire, Element::Physical));
        assert!(is_block_efficient(Element::Ice, Element::Physical));
        assert!(is_block_efficient(Element::ColdFire, Element::Physical));
    }

    #[test]
    fn block_efficient_vs_fire() {
        // Ice and ColdFire efficient vs fire
        assert!(is_block_efficient(Element::Ice, Element::Fire));
        assert!(is_block_efficient(Element::ColdFire, Element::Fire));
        assert!(!is_block_efficient(Element::Physical, Element::Fire));
        assert!(!is_block_efficient(Element::Fire, Element::Fire));
    }

    #[test]
    fn block_efficient_vs_cold_fire() {
        // Only ColdFire efficient vs ColdFire
        assert!(is_block_efficient(Element::ColdFire, Element::ColdFire));
        assert!(!is_block_efficient(Element::Physical, Element::ColdFire));
        assert!(!is_block_efficient(Element::Fire, Element::ColdFire));
        assert!(!is_block_efficient(Element::Ice, Element::ColdFire));
    }

    // ---- calculate_effective_block ----

    #[test]
    fn effective_block_all_efficient() {
        let block = ElementalValues {
            physical: 3,
            fire: 0,
            ice: 0,
            cold_fire: 0,
        };
        // All efficient vs physical
        assert_eq!(calculate_effective_block(&block, Element::Physical), 3);
    }

    #[test]
    fn effective_block_mixed_efficiency() {
        let block = ElementalValues {
            physical: 4,
            fire: 0,
            ice: 2,
            cold_fire: 0,
        };
        // vs Fire: physical inefficient (4/2=2), ice efficient (2). Total = 4
        assert_eq!(calculate_effective_block(&block, Element::Fire), 4);
    }

    // ---- resolve_block ----

    #[test]
    fn resolve_block_success() {
        // Prowlers: 4 physical attack, not swift
        let def = get_enemy(ENEMY_PROWLERS).unwrap();
        let block = ElementalValues {
            physical: 5,
            fire: 0,
            ice: 0,
            cold_fire: 0,
        };

        let result = resolve_block(&block, def, 0);
        assert!(result.success);
        assert_eq!(result.required, 4);
        assert_eq!(result.effective_block, 5);
    }

    #[test]
    fn resolve_block_failure() {
        let def = get_enemy(ENEMY_PROWLERS).unwrap();
        let block = ElementalValues {
            physical: 3,
            fire: 0,
            ice: 0,
            cold_fire: 0,
        };

        let result = resolve_block(&block, def, 0);
        assert!(!result.success);
        assert_eq!(result.required, 4);
    }

    #[test]
    fn resolve_block_swift_doubles_requirement() {
        // Wolf Riders: 3 physical attack, Swift
        let def = get_enemy(ENEMY_WOLF_RIDERS).unwrap();
        let block = ElementalValues {
            physical: 5,
            fire: 0,
            ice: 0,
            cold_fire: 0,
        };

        let result = resolve_block(&block, def, 0);
        assert!(!result.success); // Need 6, only have 5
        assert_eq!(result.required, 6); // Swift doubles from 3 to 6

        let big_block = ElementalValues {
            physical: 6,
            fire: 0,
            ice: 0,
            cold_fire: 0,
        };
        let result2 = resolve_block(&big_block, def, 0);
        assert!(result2.success);
    }

    // ---- resolve_attack ----

    #[test]
    fn resolve_attack_success() {
        // Prowlers: armor 3, fame 2, no resistances
        let def = get_enemy(ENEMY_PROWLERS).unwrap();
        let enemy = CombatEnemy {
            instance_id: "enemy_0".into(),
            enemy_id: ENEMY_PROWLERS.into(),
            is_blocked: false,
            is_defeated: false,
            damage_assigned: false,
            is_required_for_conquest: false,
            summoned_by_instance_id: None,
            is_summoner_hidden: false,
            attacks_blocked: vec![false],
            attacks_damage_assigned: vec![false],
            attacks_cancelled: vec![false],
            origin: CombatEnemyOrigin::default(),
        };

        let attack = ElementalValues {
            physical: 4,
            fire: 0,
            ice: 0,
            cold_fire: 0,
        };

        let result = resolve_attack(&attack, &[(&enemy, def)], CombatPhase::Attack, &BTreeMap::new());
        assert!(result.success);
        assert_eq!(result.effective_attack, 4);
        assert_eq!(result.total_armor, 3);
    }

    #[test]
    fn resolve_attack_failure() {
        let def = get_enemy(ENEMY_PROWLERS).unwrap();
        let enemy = CombatEnemy {
            instance_id: "enemy_0".into(),
            enemy_id: ENEMY_PROWLERS.into(),
            is_blocked: false,
            is_defeated: false,
            damage_assigned: false,
            is_required_for_conquest: false,
            summoned_by_instance_id: None,
            is_summoner_hidden: false,
            attacks_blocked: vec![false],
            attacks_damage_assigned: vec![false],
            attacks_cancelled: vec![false],
            origin: CombatEnemyOrigin::default(),
        };

        let attack = ElementalValues {
            physical: 2,
            fire: 0,
            ice: 0,
            cold_fire: 0,
        };

        let result = resolve_attack(&attack, &[(&enemy, def)], CombatPhase::Attack, &BTreeMap::new());
        assert!(!result.success);
    }

    #[test]
    fn resolve_attack_resistance_halves() {
        // Ironclads: armor 3, Physical resistance, fame 4
        let def = get_enemy(ENEMY_IRONCLADS).unwrap();
        let enemy = CombatEnemy {
            instance_id: "enemy_0".into(),
            enemy_id: ENEMY_IRONCLADS.into(),
            is_blocked: false,
            is_defeated: false,
            damage_assigned: false,
            is_required_for_conquest: false,
            summoned_by_instance_id: None,
            is_summoner_hidden: false,
            attacks_blocked: vec![false],
            attacks_damage_assigned: vec![false],
            attacks_cancelled: vec![false],
            origin: CombatEnemyOrigin::default(),
        };

        // 5 physical → halved to 2 (5/2=2) → not enough vs armor 3
        let attack = ElementalValues {
            physical: 5,
            fire: 0,
            ice: 0,
            cold_fire: 0,
        };
        let result = resolve_attack(&attack, &[(&enemy, def)], CombatPhase::Attack, &BTreeMap::new());
        assert!(!result.success);
        assert_eq!(result.effective_attack, 2);

        // 6 physical → halved to 3 → meets armor 3
        let attack2 = ElementalValues {
            physical: 6,
            fire: 0,
            ice: 0,
            cold_fire: 0,
        };
        let result2 = resolve_attack(&attack2, &[(&enemy, def)], CombatPhase::Attack, &BTreeMap::new());
        assert!(result2.success);
    }

    // ---- get_enemy_armor_for_phase ----

    #[test]
    fn elusive_armor_uses_higher_value_in_ranged_siege() {
        // Orc Tracker: armor=3, armor_elusive=6
        // Per rulebook: elusive enemies always use the HIGHER armor in Ranged/Siege
        let def = get_enemy(ENEMY_ORC_TRACKER).unwrap();
        assert_eq!(get_enemy_armor_for_phase(def, CombatPhase::RangedSiege, false), 6);
    }

    #[test]
    fn elusive_armor_uses_lower_value_in_attack_when_blocked() {
        // Per rulebook: if ALL attacks were blocked, use the lower armor in Attack phase
        let def = get_enemy(ENEMY_ORC_TRACKER).unwrap();
        assert_eq!(get_enemy_armor_for_phase(def, CombatPhase::Attack, true), 3);
    }

    #[test]
    fn elusive_armor_uses_higher_value_in_attack_when_not_blocked() {
        // Per rulebook: if NOT all attacks were blocked, keep the higher armor
        let def = get_enemy(ENEMY_ORC_TRACKER).unwrap();
        assert_eq!(get_enemy_armor_for_phase(def, CombatPhase::Attack, false), 6);
    }

    #[test]
    fn non_elusive_enemy_armor_unaffected_by_blocked_flag() {
        // Non-elusive enemies always use base armor regardless of phase/blocked
        let def = get_enemy(ENEMY_PROWLERS).unwrap(); // armor 3
        assert_eq!(get_enemy_armor_for_phase(def, CombatPhase::RangedSiege, false), 3);
        assert_eq!(get_enemy_armor_for_phase(def, CombatPhase::Attack, false), 3);
        assert_eq!(get_enemy_armor_for_phase(def, CombatPhase::Attack, true), 3);
    }

    // ---- calculate_hero_wounds ----

    #[test]
    fn hero_wounds_basic() {
        // Prowlers: 4 physical, no Brutal/Poison
        let def = get_enemy(ENEMY_PROWLERS).unwrap();

        // armor 2: ceil(4/2) = 2 wounds
        let (wounds, poison) = calculate_hero_wounds(def, 0, 2);
        assert_eq!(wounds, 2);
        assert!(!poison);

        // armor 3: ceil(4/3) = 2 wounds
        let (wounds2, _) = calculate_hero_wounds(def, 0, 3);
        assert_eq!(wounds2, 2);

        // armor 4: ceil(4/4) = 1 wound
        let (wounds3, _) = calculate_hero_wounds(def, 0, 4);
        assert_eq!(wounds3, 1);
    }

    #[test]
    fn hero_wounds_brutal_doubles() {
        // Ironclads: 4 physical, Brutal
        let def = get_enemy(ENEMY_IRONCLADS).unwrap();

        // Brutal doubles: effective 8, armor 2: ceil(8/2) = 4 wounds
        let (wounds, _) = calculate_hero_wounds(def, 0, 2);
        assert_eq!(wounds, 4);
    }

    #[test]
    fn hero_wounds_poison() {
        // Cursed Hags: 3 physical, Poison
        let def = get_enemy(ENEMY_CURSED_HAGS).unwrap();
        let (wounds, poison) = calculate_hero_wounds(def, 0, 2);
        assert_eq!(wounds, 2); // ceil(3/2) = 2
        assert!(poison);
    }

    #[test]
    fn hero_wounds_zero_damage() {
        // Orc Summoners: 0 attack
        let def = get_enemy(ENEMY_ORC_SUMMONERS).unwrap();
        let (wounds, _) = calculate_hero_wounds(def, 0, 2);
        assert_eq!(wounds, 0);
    }

    // ---- combine_resistances ----

    #[test]
    fn combine_resistances_union() {
        let ironclads = get_enemy(ENEMY_IRONCLADS).unwrap(); // Physical
        let skeletal = get_enemy(ENEMY_SKELETAL_WARRIORS).unwrap(); // Fire
        let combined = combine_resistances(&[ironclads, skeletal]);
        assert!(combined.contains(&ResistanceElement::Physical));
        assert!(combined.contains(&ResistanceElement::Fire));
        assert_eq!(combined.len(), 2);
    }

    // ---- subtract_elements ----

    #[test]
    fn subtract_elements_clamps_zero() {
        let a = ElementalValues {
            physical: 3,
            fire: 1,
            ice: 0,
            cold_fire: 5,
        };
        let b = ElementalValues {
            physical: 5,
            fire: 0,
            ice: 2,
            cold_fire: 3,
        };
        let result = subtract_elements(&a, &b);
        assert_eq!(result.physical, 0);
        assert_eq!(result.fire, 1);
        assert_eq!(result.ice, 0);
        assert_eq!(result.cold_fire, 2);
    }

    // ---- reputation on defeat ----

    // ---- get_effective_armor ----

    #[test]
    fn effective_armor_includes_vampiric_and_defend() {
        let def = get_enemy(ENEMY_PROWLERS).unwrap(); // armor 3
        assert_eq!(get_effective_armor(def, CombatPhase::Attack, 0, 0, false), 3);
        assert_eq!(get_effective_armor(def, CombatPhase::Attack, 2, 0, false), 5);
        assert_eq!(get_effective_armor(def, CombatPhase::Attack, 0, 1, false), 4);
        assert_eq!(get_effective_armor(def, CombatPhase::Attack, 2, 1, false), 6);
    }

    #[test]
    fn effective_armor_elusive_plus_bonuses() {
        let def = get_enemy(ENEMY_ORC_TRACKER).unwrap(); // armor 3, elusive armor 6
        // Ranged/Siege: always higher armor (6) + bonuses
        assert_eq!(get_effective_armor(def, CombatPhase::RangedSiege, 1, 0, false), 7);
        // Attack not blocked: higher armor (6) + bonuses
        assert_eq!(get_effective_armor(def, CombatPhase::Attack, 1, 0, false), 7);
        // Attack blocked: lower armor (3) + bonuses
        assert_eq!(get_effective_armor(def, CombatPhase::Attack, 1, 0, true), 4);
    }

    // ---- resolve_attack with bonus armor ----

    #[test]
    fn resolve_attack_with_vampiric_bonus() {
        // Gibbering Ghouls: armor 4, Vampiric
        let def = get_enemy(ENEMY_GIBBERING_GHOULS).unwrap();
        let enemy = CombatEnemy {
            instance_id: "enemy_0".into(),
            enemy_id: ENEMY_GIBBERING_GHOULS.into(),
            is_blocked: false,
            is_defeated: false,
            damage_assigned: false,
            is_required_for_conquest: false,
            summoned_by_instance_id: None,
            is_summoner_hidden: false,
            attacks_blocked: vec![false],
            attacks_damage_assigned: vec![false],
            attacks_cancelled: vec![false],
            origin: CombatEnemyOrigin::default(),
        };

        let attack = ElementalValues { physical: 6, fire: 0, ice: 0, cold_fire: 0 };

        // Without bonus: 6 >= 4, success
        let result = resolve_attack(&attack, &[(&enemy, def)], CombatPhase::Attack, &BTreeMap::new());
        assert!(result.success);

        // With +3 vampiric bonus: 6 < 7, failure
        let mut bonus = BTreeMap::new();
        bonus.insert("enemy_0".to_string(), 3i32);
        let result = resolve_attack(&attack, &[(&enemy, def)], CombatPhase::Attack, &bonus);
        assert!(!result.success);
        assert_eq!(result.total_armor, 7);
    }

    // ---- auto_assign_defend ----

    #[test]
    fn auto_assign_defend_basic() {
        // Corrupted Priests: Defend with defend=1
        let defender = CombatEnemy {
            instance_id: "enemy_0".into(),
            enemy_id: ENEMY_CORRUPTED_PRIESTS.into(),
            is_blocked: false,
            is_defeated: false,
            damage_assigned: false,
            is_required_for_conquest: false,
            summoned_by_instance_id: None,
            is_summoner_hidden: false,
            attacks_blocked: vec![false],
            attacks_damage_assigned: vec![false],
            attacks_cancelled: vec![false],
            origin: CombatEnemyOrigin::default(),
        };
        let target = CombatEnemy {
            instance_id: "enemy_1".into(),
            enemy_id: ENEMY_PROWLERS.into(),
            is_blocked: false,
            is_defeated: false,
            damage_assigned: false,
            is_required_for_conquest: false,
            summoned_by_instance_id: None,
            is_summoner_hidden: false,
            attacks_blocked: vec![false],
            attacks_damage_assigned: vec![false],
            attacks_cancelled: vec![false],
            origin: CombatEnemyOrigin::default(),
        };

        let enemies = vec![defender, target];
        let target_ids = vec![CombatInstanceId::from("enemy_1")];
        let used = BTreeMap::new();

        let result = plan_defend(enemies.iter(), &target_ids, &used, &BTreeMap::new(), &[], None);
        assert_eq!(
            result[0],
            DefendAssignment {
                defender: enemies[0].instance_id.clone(),
                target: target_ids[0].clone(),
                bonus: 1,
            },
        );
    }

    #[test]
    fn auto_assign_defend_already_used() {
        let defender = CombatEnemy {
            instance_id: "enemy_0".into(),
            enemy_id: ENEMY_CORRUPTED_PRIESTS.into(),
            is_blocked: false,
            is_defeated: false,
            damage_assigned: false,
            is_required_for_conquest: false,
            summoned_by_instance_id: None,
            is_summoner_hidden: false,
            attacks_blocked: vec![false],
            attacks_damage_assigned: vec![false],
            attacks_cancelled: vec![false],
            origin: CombatEnemyOrigin::default(),
        };

        let enemies = vec![defender];
        let target_ids = vec![CombatInstanceId::from("enemy_0")];
        let mut used = BTreeMap::new();
        used.insert("enemy_0".to_string(), "some_target".to_string());

        let result = plan_defend(enemies.iter(), &target_ids, &used, &BTreeMap::new(), &[], None);
        assert!(result.is_empty());
    }

    #[test]
    fn auto_assign_defend_self() {
        // Defender can defend itself when targeted
        let defender = CombatEnemy {
            instance_id: "enemy_0".into(),
            enemy_id: ENEMY_ELVEN_PROTECTORS.into(), // Defend with defend=2
            is_blocked: false,
            is_defeated: false,
            damage_assigned: false,
            is_required_for_conquest: false,
            summoned_by_instance_id: None,
            is_summoner_hidden: false,
            attacks_blocked: vec![false],
            attacks_damage_assigned: vec![false],
            attacks_cancelled: vec![false],
            origin: CombatEnemyOrigin::default(),
        };

        let enemies = vec![defender];
        let target_ids = vec![CombatInstanceId::from("enemy_0")];
        let used = BTreeMap::new();

        let result = plan_defend(enemies.iter(), &target_ids, &used, &BTreeMap::new(), &[], None);
        assert_eq!(
            result[0],
            DefendAssignment {
                defender: enemies[0].instance_id.clone(),
                target: target_ids[0].clone(),
                bonus: 2,
            },
        );
    }

    #[test]
    fn auto_assign_defend_multiple_defenders() {
        // Two defenders protect two targets
        let defender1 = CombatEnemy {
            instance_id: "enemy_0".into(),
            enemy_id: ENEMY_CORRUPTED_PRIESTS.into(), // defend=1
            is_blocked: false,
            is_defeated: false,
            damage_assigned: false,
            is_required_for_conquest: false,
            summoned_by_instance_id: None,
            is_summoner_hidden: false,
            attacks_blocked: vec![false],
            attacks_damage_assigned: vec![false],
            attacks_cancelled: vec![false],
            origin: CombatEnemyOrigin::default(),
        };
        let defender2 = CombatEnemy {
            instance_id: "enemy_1".into(),
            enemy_id: ENEMY_ELVEN_PROTECTORS.into(), // defend=2
            is_blocked: false,
            is_defeated: false,
            damage_assigned: false,
            is_required_for_conquest: false,
            summoned_by_instance_id: None,
            is_summoner_hidden: false,
            attacks_blocked: vec![false],
            attacks_damage_assigned: vec![false],
            attacks_cancelled: vec![false],
            origin: CombatEnemyOrigin::default(),
        };
        let target = CombatEnemy {
            instance_id: "enemy_2".into(),
            enemy_id: ENEMY_PROWLERS.into(),
            is_blocked: false,
            is_defeated: false,
            damage_assigned: false,
            is_required_for_conquest: false,
            summoned_by_instance_id: None,
            is_summoner_hidden: false,
            attacks_blocked: vec![false],
            attacks_damage_assigned: vec![false],
            attacks_cancelled: vec![false],
            origin: CombatEnemyOrigin::default(),
        };

        let enemies = vec![defender1, defender2, target];
        // Attack two targets
        let target_ids = vec![
            CombatInstanceId::from("enemy_1"),
            CombatInstanceId::from("enemy_2"),
        ];
        let used = BTreeMap::new();

        let result = plan_defend(enemies.iter(), &target_ids, &used, &BTreeMap::new(), &[], None);
        // First defender (corrupted_priests, defend=1) protects enemy_1
        assert_eq!(
            result[0],
            DefendAssignment {
                defender: enemies[0].instance_id.clone(),
                target: target_ids[0].clone(),
                bonus: 1,
            },
        );
        assert_eq!(
            result[1],
            DefendAssignment {
                defender: enemies[1].instance_id.clone(),
                target: target_ids[1].clone(),
                bonus: 2,
            },
        );
    }

    #[test]
    fn auto_assign_defend_skips_already_defended() {
        // If a target already has a persisted defend bonus, auto_assign_defend
        // should not consume another defender for it (FAQ S29).
        let defender = CombatEnemy {
            instance_id: "enemy_0".into(),
            enemy_id: ENEMY_CORRUPTED_PRIESTS.into(), // defend=1
            is_blocked: false,
            is_defeated: false,
            damage_assigned: false,
            is_required_for_conquest: false,
            summoned_by_instance_id: None,
            is_summoner_hidden: false,
            attacks_blocked: vec![false],
            attacks_damage_assigned: vec![false],
            attacks_cancelled: vec![false],
            origin: CombatEnemyOrigin::default(),
        };
        let target = CombatEnemy {
            instance_id: "enemy_1".into(),
            enemy_id: ENEMY_PROWLERS.into(),
            is_blocked: false,
            is_defeated: false,
            damage_assigned: false,
            is_required_for_conquest: false,
            summoned_by_instance_id: None,
            is_summoner_hidden: false,
            attacks_blocked: vec![false],
            attacks_damage_assigned: vec![false],
            attacks_cancelled: vec![false],
            origin: CombatEnemyOrigin::default(),
        };

        let enemies = vec![defender, target];
        let target_ids = vec![CombatInstanceId::from("enemy_1")];
        let used = BTreeMap::new();
        // enemy_1 already has a persisted defend bonus from a prior attack
        let mut existing_bonuses = BTreeMap::new();
        existing_bonuses.insert("enemy_1".to_string(), 1);

        let result = plan_defend(enemies.iter(), &target_ids, &used, &existing_bonuses, &[], None);
        // No new assignment because the target already has a bonus
        assert!(result.is_empty());
    }

    // =========================================================================
    // City defender bonus tests
    // =========================================================================

    #[test]
    fn white_city_armor_bonus() {
        assert_eq!(city_armor_bonus(Some(BasicManaColor::White)), 1);
        assert_eq!(city_armor_bonus(Some(BasicManaColor::Blue)), 0);
        assert_eq!(city_armor_bonus(Some(BasicManaColor::Red)), 0);
        assert_eq!(city_armor_bonus(Some(BasicManaColor::Green)), 0);
        assert_eq!(city_armor_bonus(None), 0);
    }

    #[test]
    fn blue_city_attack_bonus_fire() {
        // Fire attack: +2
        assert_eq!(city_attack_bonus(Some(BasicManaColor::Blue), Element::Fire), 2);
    }

    #[test]
    fn blue_city_attack_bonus_ice() {
        // Ice attack: +2
        assert_eq!(city_attack_bonus(Some(BasicManaColor::Blue), Element::Ice), 2);
    }

    #[test]
    fn blue_city_attack_bonus_cold_fire() {
        // ColdFire attack: +1
        assert_eq!(city_attack_bonus(Some(BasicManaColor::Blue), Element::ColdFire), 1);
    }

    #[test]
    fn blue_city_no_bonus_physical() {
        // Physical attack: no bonus at blue city
        assert_eq!(city_attack_bonus(Some(BasicManaColor::Blue), Element::Physical), 0);
    }

    #[test]
    fn non_blue_city_no_attack_bonus() {
        assert_eq!(city_attack_bonus(Some(BasicManaColor::Red), Element::Fire), 0);
        assert_eq!(city_attack_bonus(None, Element::Ice), 0);
    }

    #[test]
    fn red_city_grants_brutal_to_physical() {
        // Prowlers: physical attack, no innate Brutal
        let def = get_enemy(ENEMY_PROWLERS).unwrap();
        assert!(!has_ability(def, EnemyAbilityType::Brutal));
        assert!(has_ability_with_city(def, EnemyAbilityType::Brutal, Some(BasicManaColor::Red)));
    }

    #[test]
    fn red_city_no_brutal_for_non_physical() {
        // Ice Mages: ice attack — Red city shouldn't grant Brutal
        let def = get_enemy(ENEMY_ICE_MAGES).unwrap();
        assert!(!has_ability_with_city(def, EnemyAbilityType::Brutal, Some(BasicManaColor::Red)));
    }

    #[test]
    fn green_city_grants_poison_to_physical() {
        // Prowlers: physical attack, no innate Poison
        let def = get_enemy(ENEMY_PROWLERS).unwrap();
        assert!(!has_ability(def, EnemyAbilityType::Poison));
        assert!(has_ability_with_city(def, EnemyAbilityType::Poison, Some(BasicManaColor::Green)));
    }

    #[test]
    fn green_city_no_poison_for_non_physical() {
        // Fire Mages: fire attack — Green city shouldn't grant Poison
        let def = get_enemy(ENEMY_FIRE_MAGES).unwrap();
        assert!(!has_ability_with_city(def, EnemyAbilityType::Poison, Some(BasicManaColor::Green)));
    }

    #[test]
    fn white_city_effective_armor_includes_bonus() {
        // Prowlers: armor 3, White city: +1 → 4
        let def = get_enemy(ENEMY_PROWLERS).unwrap();
        let armor = get_effective_armor_with_city(def, CombatPhase::Block, 0, 0, Some(BasicManaColor::White), false);
        assert_eq!(armor, 4);
    }

    #[test]
    fn blue_city_attack_info_fire_mages() {
        // Fire Mages: base 6 Fire, Blue city +2 → 8 Fire
        let def = get_enemy(ENEMY_FIRE_MAGES).unwrap();
        let (dmg, elem, _swift) = get_enemy_attack_info_with_city(def, 0, Some(BasicManaColor::Blue));
        assert_eq!(dmg, 8);
        assert_eq!(elem, Element::Fire);
    }

    #[test]
    fn blue_city_attack_info_ice_mages() {
        // Ice Mages: base 5 Ice, Blue city +2 → 7 Ice
        let def = get_enemy(ENEMY_ICE_MAGES).unwrap();
        let (dmg, elem, _swift) = get_enemy_attack_info_with_city(def, 0, Some(BasicManaColor::Blue));
        assert_eq!(dmg, 7);
        assert_eq!(elem, Element::Ice);
    }

    #[test]
    fn blue_city_attack_info_coldfire() {
        // Corrupted Priests: base 4 ColdFire, Blue city +1 → 5 ColdFire
        let def = get_enemy(ENEMY_CORRUPTED_PRIESTS).unwrap();
        let (dmg, elem, _swift) = get_enemy_attack_info_with_city(def, 0, Some(BasicManaColor::Blue));
        assert_eq!(dmg, 5);
        assert_eq!(elem, Element::ColdFire);
    }

    #[test]
    fn blue_city_no_bonus_to_physical_attacker() {
        // Prowlers: base 4 Physical, Blue city +0 → 4 Physical
        let def = get_enemy(ENEMY_PROWLERS).unwrap();
        let (dmg, _, _) = get_enemy_attack_info_with_city(def, 0, Some(BasicManaColor::Blue));
        assert_eq!(dmg, 4);
    }

    #[test]
    fn red_city_hero_wounds_brutal_doubles() {
        // Prowlers at Red city: 4 Physical, Brutal from city → 8 effective, armor 2 → 4 wounds
        let def = get_enemy(ENEMY_PROWLERS).unwrap();
        let (wounds, is_poison) = calculate_hero_wounds_with_city(def, 0, 2, Some(BasicManaColor::Red));
        assert_eq!(wounds, 4);
        assert!(!is_poison);
    }

    #[test]
    fn green_city_hero_wounds_poison() {
        // Prowlers at Green city: 4 Physical, Poison from city → wounds=2, is_poison=true
        let def = get_enemy(ENEMY_PROWLERS).unwrap();
        let (wounds, is_poison) = calculate_hero_wounds_with_city(def, 0, 2, Some(BasicManaColor::Green));
        assert_eq!(wounds, 2); // ceil(4/2) = 2
        assert!(is_poison);
    }

    #[test]
    fn blue_city_hero_wounds_increased_damage() {
        // Fire Mages at Blue city: 6+2=8 Fire, armor 2 → ceil(8/2) = 4 wounds
        let def = get_enemy(ENEMY_FIRE_MAGES).unwrap();
        let (wounds, _) = calculate_hero_wounds_with_city(def, 0, 2, Some(BasicManaColor::Blue));
        assert_eq!(wounds, 4);
    }

    #[test]
    fn white_city_attack_needs_more_to_defeat() {
        // Prowlers: armor 3 + White city +1 = 4 total armor
        let def = get_enemy(ENEMY_PROWLERS).unwrap();
        let enemy = make_test_enemy(ENEMY_PROWLERS);

        // 3 physical attack: not enough (was enough without city bonus)
        let attack = ElementalValues { physical: 3, fire: 0, ice: 0, cold_fire: 0 };
        let result = resolve_attack_with_city(
            &attack, &[(&enemy, def)], CombatPhase::Attack, &BTreeMap::new(),
            &[], Some(BasicManaColor::White),
        );
        assert!(!result.success);

        // 4 physical: exactly enough
        let attack = ElementalValues { physical: 4, fire: 0, ice: 0, cold_fire: 0 };
        let result = resolve_attack_with_city(
            &attack, &[(&enemy, def)], CombatPhase::Attack, &BTreeMap::new(),
            &[], Some(BasicManaColor::White),
        );
        assert!(result.success);
    }

    #[test]
    fn blue_city_block_requires_more() {
        // Fire Mages: base 6 Fire attack, Blue city +2 → 8 required block
        let def = get_enemy(ENEMY_FIRE_MAGES).unwrap();

        // 7 ice block (efficient vs Fire): not enough with city bonus
        let block = ElementalValues { physical: 0, fire: 0, ice: 7, cold_fire: 0 };
        let result = resolve_block_with_city(&block, def, 0, Some(BasicManaColor::Blue));
        assert!(!result.success);
        assert_eq!(result.required, 8);

        // 8 ice block: exactly enough
        let block = ElementalValues { physical: 0, fire: 0, ice: 8, cold_fire: 0 };
        let result = resolve_block_with_city(&block, def, 0, Some(BasicManaColor::Blue));
        assert!(result.success);
    }

    #[test]
    fn no_city_color_no_bonus() {
        // All functions with city_color=None should match non-city versions
        let def = get_enemy(ENEMY_PROWLERS).unwrap();
        let (dmg, elem, swift) = get_enemy_attack_info(def, 0);
        let (dmg_c, elem_c, swift_c) = get_enemy_attack_info_with_city(def, 0, None);
        assert_eq!((dmg, elem, swift), (dmg_c, elem_c, swift_c));

        let armor = get_effective_armor(def, CombatPhase::Block, 0, 0, false);
        let armor_c = get_effective_armor_with_city(def, CombatPhase::Block, 0, 0, None, false);
        assert_eq!(armor, armor_c);
    }

    /// Helper to make a test CombatEnemy with reasonable defaults.
    fn make_test_enemy(enemy_id: &str) -> CombatEnemy {
        let def = get_enemy(enemy_id).unwrap();
        let num_attacks = if let Some(attacks) = def.attacks { attacks.len() } else { 1 };
        CombatEnemy {
            instance_id: CombatInstanceId::from("enemy_0"),
            enemy_id: EnemyId::from(enemy_id),
            is_blocked: false,
            is_defeated: false,
            damage_assigned: false,
            is_required_for_conquest: true,
            summoned_by_instance_id: None,
            is_summoner_hidden: false,
            attacks_blocked: vec![false; num_attacks],
            attacks_damage_assigned: vec![false; num_attacks],
            attacks_cancelled: vec![false; num_attacks],
            origin: CombatEnemyOrigin::default(),
        }
    }

    #[test]
    fn evaluate_hero_damage_handles_reduction_immunity_poison_and_knockout() {
        use mk_types::ids::{CardId, ModifierId};
        use mk_types::modifier::*;

        const CARD_SHIELD: &str = "test_card";
        const MOD_REDUCE_A: &str = "mod_reduce_a";
        const MOD_REDUCE_B: &str = "mod_reduce_b";

        let mut player = crate::setup::create_solo_game(42, Hero::Arythea)
            .players
            .remove(0);
        player.armor = 2;
        // Simulate Temporal Portal raising effective hand_limit above printed limit (5).
        player.hand_limit = 6;
        assert_eq!(printed_hand_limit(&player), 5);

        let make_attack = |damage: u32, is_poison: bool| EffectiveEnemyAttack {
            damage,
            reduced_to_zero: false,
            absorbed_damage: 0,
            element: Element::Physical,
            is_swift: false,
            is_poison,
            is_paralyze: false,
            is_assassination: false,
            is_brutal: false,
            is_vampiric: false,
        };
        let physical_attack = make_attack(3, false);

        // 1. Reduction reducing damage to 0 consumes modifier and preserves WOUND_IMMUNITY_ACTIVE.
        player.flags.insert(PlayerFlags::WOUND_IMMUNITY_ACTIVE);
        let mods = vec![ActiveModifier {
            id: ModifierId::from(MOD_REDUCE_A),
            source: ModifierSource::Card {
                card_id: CardId::from(CARD_SHIELD),
                player_id: player.id.clone(),
            },
            duration: ModifierDuration::Combat,
            scope: ModifierScope::SelfScope,
            effect: ModifierEffect::HeroDamageReduction {
                amount: 3,
                elements: vec![Element::Physical],
            },
            created_at_round: 1,
            created_by_player_id: player.id.clone(),
        }];
        let res = evaluate_hero_damage(&physical_attack, &player, 0, &mods);
        assert_eq!(res.hand_wounds, 0);
        assert_eq!(res.discard_wounds, 0);
        assert_eq!(res.consumed_damage_reduction_id, Some(ModifierId::from(MOD_REDUCE_A)));
        assert!(!res.wound_immunity_consumed);
        assert!(!res.knocked_out);

        // 2. Non-zero wounds with WOUND_IMMUNITY_ACTIVE consumes immunity and ignores only 1 wound.
        let res_immune = evaluate_hero_damage(&physical_attack, &player, 0, &[]);
        assert_eq!(res_immune.hand_wounds, 1);
        assert_eq!(res_immune.discard_wounds, 0);
        assert_eq!(res_immune.total_wounds, 1);
        assert!(res_immune.wound_immunity_consumed);
        assert!(!res_immune.knocked_out);

        // 3. Poison adds equal discard wounds that do NOT count toward knockout.
        player.flags.remove(PlayerFlags::WOUND_IMMUNITY_ACTIVE);
        let poison_attack = make_attack(5, true);
        // Damage 5 vs armor 2 => 3 hand wounds + 3 poison discard wounds (total 6 >= 5,
        // but hand_wounds == 3 < printed 5 so no knockout).
        let res_poison = evaluate_hero_damage(&poison_attack, &player, 0, &[]);
        assert_eq!(res_poison.hand_wounds, 3);
        assert_eq!(res_poison.discard_wounds, 3);
        assert_eq!(res_poison.total_wounds, 6);
        assert!(!res_poison.knocked_out);

        // 4. Subsequent 2 hand wounds push prior (3) + 2 == printed 5 (still < modified 6) => knocked out!
        let mods_non_matching = vec![ActiveModifier {
            id: ModifierId::from(MOD_REDUCE_B),
            source: ModifierSource::Card {
                card_id: CardId::from(CARD_SHIELD),
                player_id: player.id.clone(),
            },
            duration: ModifierDuration::Combat,
            scope: ModifierScope::SelfScope,
            effect: ModifierEffect::HeroDamageReduction {
                amount: 5,
                elements: vec![Element::Fire],
            },
            created_at_round: 1,
            created_by_player_id: player.id.clone(),
        }];
        let res_ko = evaluate_hero_damage(&physical_attack, &player, 3, &mods_non_matching);
        assert_eq!(res_ko.hand_wounds, 2);
        assert_eq!(res_ko.consumed_damage_reduction_id, None);
        assert!(res_ko.knocked_out);
    }

    #[test]
    fn has_cumbersome_enemy_in_combat_respects_nullifiers_and_assignments() {
        use mk_types::ids::ModifierId;
        use mk_types::modifier::*;

        const CARD_TEST: &str = "know_your_prey";
        const MOD_NULLIFY: &str = "nullify_cumbersome";

        let pid = PlayerId::from("player_0");
        let other_pid = PlayerId::from("player_1");
        let combat = CombatState {
            enemies: vec![make_test_enemy(ENEMY_ORC_STONETHROWERS)],
            ..CombatState::default()
        };
        assert!(has_cumbersome_enemy_in_combat(&combat, &[], &pid));

        let nullifier = ActiveModifier {
            id: ModifierId::from(MOD_NULLIFY),
            source: ModifierSource::Skill {
                skill_id: mk_types::ids::SkillId::from(CARD_TEST),
                player_id: pid.clone(),
            },
            duration: ModifierDuration::Combat,
            scope: ModifierScope::OneEnemy {
                enemy_id: combat.enemies[0].instance_id.as_str().to_string(),
            },
            effect: ModifierEffect::AbilityNullifier {
                ability: Some(EnemyAbilityType::Cumbersome),
                ignore_arcane_immunity: false,
            },
            created_at_round: 1,
            created_by_player_id: pid.clone(),
        };
        assert!(!has_cumbersome_enemy_in_combat(&combat, &[nullifier], &pid));

        // Cooperative assignment: another player's Cumbersome enemy is ignored for pid.
        let mut assignments = std::collections::BTreeMap::new();
        assignments.insert(pid.as_str().to_string(), Vec::new());
        assignments.insert(
            other_pid.as_str().to_string(),
            vec![combat.enemies[0].instance_id.as_str().to_string()],
        );
        let coop_combat = CombatState {
            enemy_assignments: Some(assignments),
            ..combat
        };
        assert!(!has_cumbersome_enemy_in_combat(&coop_combat, &[], &pid));
        assert!(has_cumbersome_enemy_in_combat(&coop_combat, &[], &other_pid));
    }

    #[test]
    fn effective_unit_resistances_unions_printed_and_granted_without_duplicates() {
        use mk_data::cards::CARD_FORCE_OF_NATURE;
        use mk_data::units::{get_unit, UNIT_ALTEM_MAGES, UNIT_FIRE_MAGES, UNIT_PEASANTS};
        use mk_types::ids::{CardId, ModifierId};
        use mk_types::modifier::*;

        const MOD_GRANT_ICE: &str = "grant_ice";
        const MOD_GRANT_DUP_FIRE: &str = "grant_dup_fire";

        let mut state = crate::setup::create_solo_game(42, Hero::Arythea);
        let pid = state.players[0].id.clone();

        // Printed-only: Fire Mages have Fire, not ColdFire; Altem Mages have Fire + Ice -> ColdFire.
        let fire_mages = get_unit(UNIT_FIRE_MAGES).unwrap();
        let altem_mages = get_unit(UNIT_ALTEM_MAGES).unwrap();
        let peasants = get_unit(UNIT_PEASANTS).unwrap();

        let fm_printed = effective_unit_resistances(
            &state.players[0],
            0,
            fire_mages.resistances,
            &state.active_modifiers,
        );
        assert_eq!(fm_printed, vec![ResistanceElement::Fire]);
        assert!(!is_attack_resisted(Element::ColdFire, &fm_printed));

        let am_printed = effective_unit_resistances(
            &state.players[0],
            0,
            altem_mages.resistances,
            &state.active_modifiers,
        );
        assert!(is_attack_resisted(Element::ColdFire, &am_printed));
        assert!(effective_unit_resistances(
            &state.players[0],
            0,
            peasants.resistances,
            &state.active_modifiers,
        )
        .is_empty());

        // Grant Ice (OneUnit unit_index 0) + duplicate Fire (AllUnits): union should contain [Fire, Ice] deduplicated
        state.active_modifiers.push(ActiveModifier {
            id: ModifierId::from(MOD_GRANT_ICE),
            source: ModifierSource::Card {
                card_id: CardId::from(CARD_FORCE_OF_NATURE),
                player_id: pid.clone(),
            },
            duration: ModifierDuration::Combat,
            scope: ModifierScope::OneUnit { unit_index: 0 },
            effect: ModifierEffect::GrantResistances {
                resistances: vec![ResistanceElement::Ice],
            },
            created_at_round: 1,
            created_by_player_id: pid.clone(),
        });
        state.active_modifiers.push(ActiveModifier {
            id: ModifierId::from(MOD_GRANT_DUP_FIRE),
            source: ModifierSource::Card {
                card_id: CardId::from(CARD_FORCE_OF_NATURE),
                player_id: pid.clone(),
            },
            duration: ModifierDuration::Combat,
            scope: ModifierScope::AllUnits,
            effect: ModifierEffect::GrantResistances {
                resistances: vec![ResistanceElement::Fire],
            },
            created_at_round: 1,
            created_by_player_id: pid,
        });

        let fm_combined = effective_unit_resistances(
            &state.players[0],
            0,
            fire_mages.resistances,
            &state.active_modifiers,
        );
        assert_eq!(
            fm_combined,
            vec![ResistanceElement::Fire, ResistanceElement::Ice]
        );
        assert!(is_attack_resisted(Element::ColdFire, &fm_combined));

        // Unit index 1 only gets AllUnits (Fire), not OneUnit { unit_index: 0 } (Ice).
        let other_unit = effective_unit_resistances(
            &state.players[0],
            1,
            peasants.resistances,
            &state.active_modifiers,
        );
        assert_eq!(other_unit, vec![ResistanceElement::Fire]);
        assert!(!is_attack_resisted(Element::ColdFire, &other_unit));
    }

    #[test]
    fn banner_of_protection_grants_armor_and_deduplicated_resistances() {
        use mk_data::cards::CARD_BANNER_OF_PROTECTION;
        use mk_data::units::{get_unit, UNIT_FIRE_MAGES, UNIT_PEASANTS};
        use mk_types::ids::{CardId, UnitId};

        const UNIT_PEASANTS_ID: &str = "unit_peasants";
        const UNIT_FIRE_MAGES_ID: &str = "unit_fire_mages";

        let mut state = crate::setup::create_solo_game(42, Hero::Arythea);
        let peasants_id = UnitInstanceId::from(UNIT_PEASANTS_ID);
        let fire_mages_id = UnitInstanceId::from(UNIT_FIRE_MAGES_ID);
        let peasants_def = get_unit(UNIT_PEASANTS).unwrap();
        let fire_mages_def = get_unit(UNIT_FIRE_MAGES).unwrap();

        state.players[0].units.push(PlayerUnit {
            instance_id: peasants_id.clone(),
            unit_id: UnitId::from(UNIT_PEASANTS),
            level: peasants_def.level,
            state: UnitState::Ready,
            wounded: false,
            poisoned: false,
            used_resistance_this_combat: false,
            used_ability_indices: Vec::new(),
            mana_token: None,
        });
        state.players[0].units.push(PlayerUnit {
            instance_id: fire_mages_id.clone(),
            unit_id: UnitId::from(UNIT_FIRE_MAGES),
            level: fire_mages_def.level,
            state: UnitState::Ready,
            wounded: false,
            poisoned: false,
            used_resistance_this_combat: false,
            used_ability_indices: Vec::new(),
            mana_token: None,
        });
        state.players[0].attached_banners.push(BannerAttachment {
            banner_id: CardId::from(CARD_BANNER_OF_PROTECTION),
            unit_instance_id: peasants_id.clone(),
            is_used_this_round: false,
        });
        state.players[0].attached_banners.push(BannerAttachment {
            banner_id: CardId::from(CARD_BANNER_OF_PROTECTION),
            unit_instance_id: fire_mages_id.clone(),
            is_used_this_round: false,
        });

        assert_eq!(
            effective_unit_armor(&state.players[0], 0, peasants_def.armor, &state.active_modifiers),
            peasants_def.armor + 1
        );
        let peasants_res = effective_unit_resistances(
            &state.players[0],
            0,
            peasants_def.resistances,
            &state.active_modifiers,
        );
        assert_eq!(
            peasants_res,
            vec![ResistanceElement::Fire, ResistanceElement::Ice]
        );
        assert!(is_attack_resisted(Element::ColdFire, &peasants_res));

        // Fire Mages already have printed Fire resistance — must not duplicate Fire.
        let fm_res = effective_unit_resistances(
            &state.players[0],
            1,
            fire_mages_def.resistances,
            &state.active_modifiers,
        );
        assert_eq!(
            fm_res,
            vec![ResistanceElement::Fire, ResistanceElement::Ice]
        );

        // Removing the attachment immediately removes both armor and resistance buffs.
        state.players[0]
            .attached_banners
            .retain(|b| b.unit_instance_id != peasants_id);
        assert_eq!(
            effective_unit_armor(&state.players[0], 0, peasants_def.armor, &state.active_modifiers),
            peasants_def.armor
        );
        assert!(effective_unit_resistances(
            &state.players[0],
            0,
            peasants_def.resistances,
            &state.active_modifiers,
        )
        .is_empty());
    }

    #[test]
    fn calculate_unit_damage_rulebook_matrix() {
        // 0 damage: no-op regardless of resistance or abilities.
        assert_eq!(
            calculate_unit_damage(0, Element::Physical, true, true, 3, false, false, &[ResistanceElement::Physical]),
            UnitDamageResult {
                unit_destroyed: false,
                unit_wounded: false,
                unit_poisoned: false,
                resistance_used: false,
                damage_absorbed: 0,
                remaining_damage: 0,
            }
        );

        // Non-resistant: even 1 damage wounds a high-armor unit; 3 on armor 3 wounds with 0 left;
        // 5 on armor 3 wounds with 2 left.
        assert_eq!(
            calculate_unit_damage(1, Element::Physical, false, false, 7, false, false, &[]),
            UnitDamageResult {
                unit_destroyed: false,
                unit_wounded: true,
                unit_poisoned: false,
                resistance_used: false,
                damage_absorbed: 1,
                remaining_damage: 0,
            }
        );
        assert_eq!(
            calculate_unit_damage(3, Element::Physical, false, false, 3, false, false, &[]),
            UnitDamageResult {
                unit_destroyed: false,
                unit_wounded: true,
                unit_poisoned: false,
                resistance_used: false,
                damage_absorbed: 3,
                remaining_damage: 0,
            }
        );
        assert_eq!(
            calculate_unit_damage(5, Element::Physical, false, false, 3, false, false, &[]),
            UnitDamageResult {
                unit_destroyed: false,
                unit_wounded: true,
                unit_poisoned: false,
                resistance_used: false,
                damage_absorbed: 3,
                remaining_damage: 2,
            }
        );

        // Resistant: 3 on armor 3 -> unwounded, 0 left; 4 on armor 3 -> wounded, 0 left;
        // 7 on armor 3 -> wounded, 6 absorbed, 1 left.
        let phys = [ResistanceElement::Physical];
        assert_eq!(
            calculate_unit_damage(3, Element::Physical, true, true, 3, false, false, &phys),
            UnitDamageResult {
                unit_destroyed: false,
                unit_wounded: false,
                unit_poisoned: false,
                resistance_used: true,
                damage_absorbed: 3,
                remaining_damage: 0,
            }
        );
        assert_eq!(
            calculate_unit_damage(4, Element::Physical, true, false, 3, false, false, &phys),
            UnitDamageResult {
                unit_destroyed: false,
                unit_wounded: true,
                unit_poisoned: true,
                resistance_used: true,
                damage_absorbed: 4,
                remaining_damage: 0,
            }
        );
        assert_eq!(
            calculate_unit_damage(7, Element::Physical, false, true, 3, false, false, &phys),
            UnitDamageResult {
                unit_destroyed: true,
                unit_wounded: false,
                unit_poisoned: false,
                resistance_used: true,
                damage_absorbed: 6,
                remaining_damage: 1,
            }
        );

        // Already wounded or resistance already used -> cannot resist, subtracts armor once.
        assert_eq!(
            calculate_unit_damage(5, Element::Physical, false, false, 3, true, false, &phys),
            UnitDamageResult {
                unit_destroyed: true,
                unit_wounded: false,
                unit_poisoned: false,
                resistance_used: false,
                damage_absorbed: 3,
                remaining_damage: 2,
            }
        );
        assert_eq!(
            calculate_unit_damage(5, Element::Physical, false, false, 3, false, true, &phys),
            UnitDamageResult {
                unit_destroyed: false,
                unit_wounded: true,
                unit_poisoned: false,
                resistance_used: false,
                damage_absorbed: 3,
                remaining_damage: 2,
            }
        );

        // Cold Fire requires both Fire and Ice resistance.
        assert_eq!(
            calculate_unit_damage(6, Element::ColdFire, false, false, 3, false, false, &[ResistanceElement::Fire]),
            UnitDamageResult {
                unit_destroyed: false,
                unit_wounded: true,
                unit_poisoned: false,
                resistance_used: false,
                damage_absorbed: 3,
                remaining_damage: 3,
            }
        );
        assert_eq!(
            calculate_unit_damage(
                6,
                Element::ColdFire,
                false,
                false,
                3,
                false,
                false,
                &[ResistanceElement::Fire, ResistanceElement::Ice]
            ),
            UnitDamageResult {
                unit_destroyed: false,
                unit_wounded: true,
                unit_poisoned: false,
                resistance_used: true,
                damage_absorbed: 6,
                remaining_damage: 0,
            }
        );

        // Zero armor edge case: wounds unit, absorbs 0, carries over full damage.
        assert_eq!(
            calculate_unit_damage(4, Element::Physical, false, false, 0, false, false, &phys),
            UnitDamageResult {
                unit_destroyed: false,
                unit_wounded: true,
                unit_poisoned: false,
                resistance_used: true,
                damage_absorbed: 0,
                remaining_damage: 4,
            }
        );
    }

    #[test]
    fn evaluate_unit_damage_handles_fortitude_poison_paralyze_and_resistance() {
        use mk_data::units::{get_unit, UNIT_GUARDIAN_GOLEMS, UNIT_PEASANTS};
        use mk_types::ids::{CardId, UnitId};

        const UNIT_INST: &str = "u_eval";

        let mut state = crate::setup::create_solo_game(42, Hero::Arythea);
        let peasants = get_unit(UNIT_PEASANTS).unwrap();
        let golems = get_unit(UNIT_GUARDIAN_GOLEMS).unwrap();
        state.players[0].units.push(PlayerUnit {
            instance_id: UnitInstanceId::from(UNIT_INST),
            unit_id: UnitId::from(UNIT_PEASANTS),
            level: 1,
            state: UnitState::Ready,
            wounded: false,
            poisoned: false,
            used_resistance_this_combat: false,
            used_ability_indices: Vec::new(),
            mana_token: None,
        });

        let poison_attack = EffectiveEnemyAttack {
            damage: 5,
            reduced_to_zero: false,
            absorbed_damage: 0,
            element: Element::Physical,
            is_swift: false,
            is_poison: true,
            is_paralyze: false,
            is_assassination: false,
            is_brutal: false,
            is_vampiric: false,
        };
        let paralyze_attack = EffectiveEnemyAttack {
            damage: 4,
            reduced_to_zero: false,
            absorbed_damage: 0,
            element: Element::Physical,
            is_swift: false,
            is_poison: false,
            is_paralyze: true,
            is_assassination: false,
            is_brutal: false,
            is_vampiric: false,
        };

        // 1. Poison without Fortitude: wounded + poisoned, Armor 3 absorbs 3, carries over 2.
        assert_eq!(
            evaluate_unit_damage(&poison_attack, &state.players[0], 0, peasants, &[]),
            UnitDamageResolution {
                unit_destroyed: false,
                unit_wounded: true,
                unit_poisoned: true,
                fortitude_negated: false,
                sets_used_resistance: false,
                damage_absorbed: 3,
                remaining_damage: 2,
            }
        );

        // 2. Attach ready Banner of Fortitude: negates Poison wound and locks out unit; carryover stays.
        state.players[0].attached_banners.push(BannerAttachment {
            banner_id: CardId::from(CARD_BANNER_OF_FORTITUDE),
            unit_instance_id: UnitInstanceId::from(UNIT_INST),
            is_used_this_round: false,
        });
        assert_eq!(
            evaluate_unit_damage(&poison_attack, &state.players[0], 0, peasants, &[]),
            UnitDamageResolution {
                unit_destroyed: false,
                unit_wounded: false,
                unit_poisoned: false,
                fortitude_negated: true,
                sets_used_resistance: true,
                damage_absorbed: 3,
                remaining_damage: 2,
            }
        );

        // 3. Paralyze on unwounded unit with ready Fortitude: negates destruction and locks out unit.
        assert_eq!(
            evaluate_unit_damage(&paralyze_attack, &state.players[0], 0, peasants, &[]),
            UnitDamageResolution {
                unit_destroyed: false,
                unit_wounded: false,
                unit_poisoned: false,
                fortitude_negated: true,
                sets_used_resistance: true,
                damage_absorbed: 3,
                remaining_damage: 1,
            }
        );

        // 4. Paralyze on ALREADY-WOUNDED unit with ready Fortitude: Fortitude does NOT prevent destruction.
        state.players[0].units[0].wounded = true;
        assert_eq!(
            evaluate_unit_damage(&paralyze_attack, &state.players[0], 0, peasants, &[]),
            UnitDamageResolution {
                unit_destroyed: true,
                unit_wounded: false,
                unit_poisoned: false,
                fortitude_negated: false,
                sets_used_resistance: false,
                damage_absorbed: 3,
                remaining_damage: 1,
            }
        );

        // 5. Printed Physical Resistance (Guardian Golems, Armor 3) absorbs 3 damage wound-free
        // without consuming Fortitude.
        state.players[0].units[0].wounded = false;
        state.players[0].units[0].unit_id = UnitId::from(UNIT_GUARDIAN_GOLEMS);
        let phys_3 = EffectiveEnemyAttack {
            damage: 3,
            reduced_to_zero: false,
            absorbed_damage: 0,
            element: Element::Physical,
            is_swift: false,
            is_poison: false,
            is_paralyze: false,
            is_assassination: false,
            is_brutal: false,
            is_vampiric: false,
        };
        assert_eq!(
            evaluate_unit_damage(&phys_3, &state.players[0], 0, golems, &[]),
            UnitDamageResolution {
                unit_destroyed: false,
                unit_wounded: false,
                unit_poisoned: false,
                fortitude_negated: false,
                sets_used_resistance: true,
                damage_absorbed: 3,
                remaining_damage: 0,
            }
        );
    }

    #[test]
    fn effective_enemy_has_ability_handles_printed_granted_nullified_and_arcane_immune() {
        use mk_data::enemies::EnemyDefinition;
        use mk_types::ids::{CardId, ModifierId};
        use mk_types::modifier::*;

        const TEST_ENEMY_ID: &str = "test_ambush_enemy";
        const TEST_TOKEN_ID: &str = "test_ambush_enemy_1";
        const MOD_GRANT: &str = "grant_ambush";
        const MOD_NULLIFY: &str = "nullify_ambush";
        const MOD_NULLIFY_IGNORE: &str = "nullify_ambush_ignore_ai";
        const CARD_TEST: &str = "test_card";

        let pid = PlayerId::from("player_0");
        let make_mod = |id: &str, scope: ModifierScope, effect: ModifierEffect| ActiveModifier {
            id: ModifierId::from(id),
            source: ModifierSource::Card {
                card_id: CardId::from(CARD_TEST),
                player_id: pid.clone(),
            },
            duration: ModifierDuration::Turn,
            scope,
            effect,
            created_at_round: 1,
            created_by_player_id: pid.clone(),
        };

        let printed_def = EnemyDefinition {
            id: TEST_ENEMY_ID,
            name: "Test Ambushers",
            color: EnemyColor::Green,
            attack: 3,
            attack_element: Element::Physical,
            armor: 3,
            fame: 2,
            resistances: &[],
            abilities: &[EnemyAbilityType::Ambush],
            attacks: None,
            reputation_penalty: None,
            reputation_bonus: None,
            armor_elusive: None,
            defend: None,
            copies: 1,
            faction: None,
        };
        assert!(effective_enemy_has_ability(
            &printed_def,
            TEST_TOKEN_ID,
            None,
            EnemyAbilityType::Ambush,
            &[],
        ));

        let plain_def = EnemyDefinition {
            abilities: &[],
            ..printed_def
        };
        assert!(!effective_enemy_has_ability(
            &plain_def,
            TEST_TOKEN_ID,
            None,
            EnemyAbilityType::Ambush,
            &[],
        ));

        let grant = make_mod(
            MOD_GRANT,
            ModifierScope::OneEnemy {
                enemy_id: TEST_TOKEN_ID.to_string(),
            },
            ModifierEffect::GrantEnemyAbility {
                ability: EnemyAbilityType::Ambush,
            },
        );
        assert!(effective_enemy_has_ability(
            &plain_def,
            TEST_TOKEN_ID,
            None,
            EnemyAbilityType::Ambush,
            std::slice::from_ref(&grant),
        ));

        let nullify = make_mod(
            MOD_NULLIFY,
            ModifierScope::OneEnemy {
                enemy_id: TEST_TOKEN_ID.to_string(),
            },
            ModifierEffect::AbilityNullifier {
                ability: Some(EnemyAbilityType::Ambush),
                ignore_arcane_immunity: false,
            },
        );
        assert!(!effective_enemy_has_ability(
            &printed_def,
            TEST_TOKEN_ID,
            None,
            EnemyAbilityType::Ambush,
            std::slice::from_ref(&nullify),
        ));
        assert!(!effective_enemy_has_ability(
            &plain_def,
            TEST_TOKEN_ID,
            None,
            EnemyAbilityType::Ambush,
            &[grant, nullify.clone()],
        ));

        let immune_def = EnemyDefinition {
            abilities: &[EnemyAbilityType::Ambush, EnemyAbilityType::ArcaneImmunity],
            ..printed_def
        };
        assert!(effective_enemy_has_ability(
            &immune_def,
            TEST_TOKEN_ID,
            None,
            EnemyAbilityType::Ambush,
            &[nullify],
        ));

        let nullify_ignore_ai = make_mod(
            MOD_NULLIFY_IGNORE,
            ModifierScope::AllEnemies,
            ModifierEffect::AbilityNullifier {
                ability: Some(EnemyAbilityType::Ambush),
                ignore_arcane_immunity: true,
            },
        );
        assert!(!effective_enemy_has_ability(
            &immune_def,
            TEST_TOKEN_ID,
            None,
            EnemyAbilityType::Ambush,
            &[nullify_ignore_ai],
        ));
    }

    #[test]
    fn pvp_resistance_exclusion_checks_both_colors_of_dual_color_aas() {
        use mk_data::cards::{
            CARD_CHILLING_STARE, CARD_EXPLOSIVE_BOLT, CARD_POWER_OF_CRYSTALS,
            CARD_RUSH_OF_ADRENALINE,
        };
        const TEST_PID: &str = "player_0";
        let pid = mk_types::ids::PlayerId::from(TEST_PID);
        let cases = [
            // Power of Crystals has primary Green, secondary Blue -> Ice resistance exclusion.
            (CARD_POWER_OF_CRYSTALS, Some(ResistanceElement::Ice)),
            (CARD_EXPLOSIVE_BOLT, Some(ResistanceElement::Fire)),
            (CARD_RUSH_OF_ADRENALINE, Some(ResistanceElement::Fire)),
            (CARD_CHILLING_STARE, Some(ResistanceElement::Ice)),
        ];
        for (card_id, expected) in cases {
            let source = ModifierSource::Card {
                card_id: mk_types::ids::CardId::from(card_id),
                player_id: pid.clone(),
            };
            assert_eq!(
                pvp_source_excluded_resistance(&source, None),
                expected,
                "pvp_source_excluded_resistance for {card_id}"
            );
            assert_eq!(
                crate::pvp::pvp_effective_exclude_resistance(Some(card_id), None, None),
                expected,
                "pvp_effective_exclude_resistance for {card_id}"
            );
        }

        // Verify enumeration (`pvp_select_enemy_eligible_ids`) and application
        // (`apply_pvp_select_enemy_effects`) reject resistant rival units on secondary colors.
        use mk_data::units::{UNIT_FIRE_MAGES, UNIT_ICE_MAGES};
        use mk_types::enums::{
            Hero, PvpCombatPhase, PvpDefenderAttendance, PvpSubPhase, RoundPhase, UnitState,
        };
        use mk_types::hex::HexCoord;
        use mk_types::ids::{CardId, UnitId, UnitInstanceId};
        use mk_types::pending::SelectEnemyTemplate;
        use mk_types::state::{PlayerUnit, PvpCombatState};

        const FIRE_MAGE_INST: &str = "opp_fire_mage";
        const ICE_MAGE_INST: &str = "opp_ice_mage";
        let mut state = crate::setup::create_two_player_game(42, Hero::Arythea, Hero::Tovak);
        state.round_phase = RoundPhase::PlayerTurns;
        state.players[1].units.clear();
        state.players[1].units.push(PlayerUnit {
            instance_id: UnitInstanceId::from(FIRE_MAGE_INST),
            unit_id: UnitId::from(UNIT_FIRE_MAGES),
            level: 2,
            state: UnitState::Ready,
            wounded: false,
            poisoned: false,
            used_resistance_this_combat: false,
            used_ability_indices: vec![],
            mana_token: None,
        });
        state.players[1].units.push(PlayerUnit {
            instance_id: UnitInstanceId::from(ICE_MAGE_INST),
            unit_id: UnitId::from(UNIT_ICE_MAGES),
            level: 2,
            state: UnitState::Ready,
            wounded: false,
            poisoned: false,
            used_resistance_this_combat: false,
            used_ability_indices: vec![],
            mana_token: None,
        });
        let p0 = state.players[0].id.clone();
        let p1 = state.players[1].id.clone();
        state.pvp_combat = Some(Box::new(PvpCombatState {
            aggressor_id: p0.clone(),
            aggressor_idx: 0,
            defender_id: p1.clone(),
            defender_idx: 1,
            combat_hex_coord: HexCoord::new(0, 0),
            aggressor_origin: None,
            is_at_fortified_site: false,
            phase: PvpCombatPhase::Melee,
            sub_phase: PvpSubPhase::Attack,
            current_attacker_id: Some(p0),
            defender_attendance: Some(PvpDefenderAttendance::Full),
            consecutive_passes: 0,
            pre_attendance_plunder_checked: true,
            pending_attack: None,
            swiftness_removed: false,
            current_attack_unit_ids: vec![],
            current_attack_unit_pools: Default::default(),
            current_block_unit_ids: vec![],
            current_attack_mana_spent: 0,
            last_block_reduced_to_zero_by: None,
            blocked_units_by_player: Default::default(),
            blocked_enemy_counts_by_player: Default::default(),
            possessed_attacks: Default::default(),
            deferred_melee_attacks: Default::default(),
            wounds_to_hand_by_player: Default::default(),
            non_enemy_wounds_to_hand_pre_attack: Default::default(),
        }));
        let template = SelectEnemyTemplate {
            armor_change: -1,
            ..SelectEnemyTemplate::new()
        };

        // Power of Crystals (Green primary / Blue secondary) excludes Ice-resistant units.
        let poc_eligible = crate::pvp::pvp_select_enemy_eligible_ids(
            &state,
            0,
            &template,
            Some(CARD_POWER_OF_CRYSTALS),
            None,
        );
        assert_eq!(poc_eligible, vec![FIRE_MAGE_INST.to_string()]);

        // Explosive Bolt (Red primary / White secondary) excludes Fire-resistant units.
        let eb_eligible = crate::pvp::pvp_select_enemy_eligible_ids(
            &state,
            0,
            &template,
            Some(CARD_EXPLOSIVE_BOLT),
            None,
        );
        assert_eq!(eb_eligible, vec![ICE_MAGE_INST.to_string()]);

        // Application-time modifier records the same effective Ice resistance exclusion.
        let poc_id = Some(CardId::from(CARD_POWER_OF_CRYSTALS));
        crate::pvp::apply_pvp_select_enemy_effects(
            &mut state,
            0,
            &None,
            poc_id.as_ref(),
            None,
            FIRE_MAGE_INST,
            &template,
        )
        .unwrap();
        assert!(state.active_modifiers.iter().any(|m| matches!(
            &m.effect,
            ModifierEffect::EnemyStat {
                exclude_resistance: Some(ResistanceElement::Ice),
                ..
            }
        )));
    }
}
