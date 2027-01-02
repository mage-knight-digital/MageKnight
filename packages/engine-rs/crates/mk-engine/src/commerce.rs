//! Shared site commerce eligibility, costing, and pre-mutation validation.
//!
//! Single source of truth for reputation/shield influence bonuses, site access
//! rules, healing/commerce/recruitment calculations, and full transaction
//! validation shared between `legal_actions` and `action_pipeline`.

use arrayvec::ArrayVec;
use mk_data::cards::{get_spell_color, CARD_BANNER_OF_COMMAND, CARD_WOUND};
use mk_data::levels::get_level_stats;
use mk_data::sites::{
    acts_as_magical_glade, healing_cost, is_inhabited, CITY_AA_PURCHASE_COST,
    CITY_ARTIFACT_PURCHASE_COST, CITY_ELITE_UNIT_COST, MONASTERY_AA_PURCHASE_COST,
    SPELL_PURCHASE_COST, X_SPACE_REPUTATION,
};
pub(crate) use mk_data::sites::reputation_influence_bonus;
use mk_data::skills::SKILL_NOROWAS_BONDS_OF_LOYALTY;
use mk_data::units::{get_unit, is_hero_unit, UnitDefinition, UNIT_THUGS};
use mk_types::enums::{BasicManaColor, GamePhase, RecruitSite, RoundPhase, SiteType};
use mk_types::hex::HexCoord;
use mk_types::ids::{CardId, ModifierId, PlayerId, UnitId, UnitInstanceId};
use mk_types::legal_action::LegalAction;
use mk_types::modifier::{LearningDestination, ModifierEffect, RuleOverride};
use mk_types::state::{
    GameState, PlayerFlags, PlayerState, PlayerUnit, Site, VolkareCoopPhase,
};

use crate::mana::can_afford_basic_mana;

// =============================================================================
// Reputation & city shield influence bonus
// =============================================================================

/// Effective position on the Reputation track for `player_idx`.
///
/// Returns `0` when `RuleOverride::IgnoreReputation` is active (Krang's
/// *Arcane Disguise* option 2), suppressing all reputation-track position
/// effects without mutating `player.reputation` or suppressing city shields.
pub(crate) fn effective_reputation(state: &GameState, player_idx: usize) -> i8 {
    if crate::modifiers::is_rule_active(state, player_idx, RuleOverride::IgnoreReputation) {
        0
    } else {
        state.players[player_idx].reputation
    }
}

/// Whether `player_idx` is blocked from interacting at inhabited sites by
/// standing on the X space (`-7`) of the Reputation track.
pub(crate) fn is_blocked_by_x_space_reputation(state: &GameState, player_idx: usize) -> bool {
    effective_reputation(state, player_idx) == X_SPACE_REPUTATION
}

/// Non-reputation guard that prevents site and conquered-camp interaction.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum NonRepInteractionBlock {
    InCombat,
    SharingNonExemptHex,
    Resting,
}

/// Shared non-reputation gate for inhabited-site and conquered-camp interaction.
pub(crate) fn non_reputation_interaction_block(
    state: &GameState,
    player_idx: usize,
    include_pvp_combat: bool,
) -> Option<NonRepInteractionBlock> {
    let in_combat = if include_pvp_combat {
        crate::pvp::is_in_any_combat(state)
    } else {
        state.combat.is_some()
    };
    if in_combat {
        return Some(NonRepInteractionBlock::InCombat);
    }
    if crate::pvp::is_sharing_non_exempt_hex(state, player_idx) {
        return Some(NonRepInteractionBlock::SharingNonExemptHex);
    }
    if state.players[player_idx]
        .flags
        .intersects(PlayerFlags::IS_RESTING | PlayerFlags::HAS_RESTED_THIS_TURN)
    {
        return Some(NonRepInteractionBlock::Resting);
    }
    None
}

/// Whether `player_idx` is currently on a hex where site or conquered-camp
/// interaction would be available except for standing on the X space (`-7`).
///
/// Mirrors the interaction guards in `legal_actions::sites` and
/// `legal_actions::units`, including `RuleOverride::IgnoreReputation`,
/// combat/resting/shared-hex/turn-eligibility guards, conquered Volkare's Camp
/// adjacency, and Magical Glade / Hidden Valley unit recruitment.
pub(crate) fn site_interaction_blocked_by_reputation(
    state: &GameState,
    player_idx: usize,
) -> bool {
    if !is_blocked_by_x_space_reputation(state, player_idx)
        || state.phase != GamePhase::Round
        || state.game_ended
        || state.round_phase != RoundPhase::PlayerTurns
        || !crate::legal_actions::is_active_player(state, player_idx)
        || crate::legal_actions::immediate_blocking_pending_player_idx(state).is_some()
        || state.pending_volkare_attack.is_some()
        || state.pending_ghostly_attack.is_some()
        || state.pending_cooperative_assault.is_some()
        || state.pending_cooperative_assault_end_turn.is_some()
        || state.pending_volkare_coop.as_ref().is_some_and(|c| {
            matches!(
                c.phase,
                VolkareCoopPhase::Proposing | VolkareCoopPhase::AwaitingResponses
            )
        })
        || crate::cooperative_assault::is_in_cooperative_pre_move(state, player_idx)
        || crate::volkare_coop::is_in_pre_move(state, player_idx)
        || non_reputation_interaction_block(state, player_idx, true).is_some()
    {
        return false;
    }
    let player = &state.players[player_idx];
    if player.pending.active.is_some()
        || player.maze_entry.is_some()
        || player.has_immediate_spend_mana()
        || player
            .flags
            .intersects(PlayerFlags::KNOCKED_OUT | PlayerFlags::IS_PEACEFUL_MOMENT_HEALING)
        || crate::legal_actions::utils::must_forfeit_or_announce(state, player)
        || crate::legal_actions::utils::all_wounds_blocks_turn(state, player)
    {
        return false;
    }
    let Some(pos) = player.position else {
        return false;
    };
    let Some(hex_state) = state.map.hexes.get(&pos.key()) else {
        return false;
    };
    let site = hex_state.site.as_ref();
    if player.flags.contains(PlayerFlags::IS_INTERACTING) {
        let camp_adjacent =
            crate::volkare::conquered_volkare_camp_at_or_adjacent(state, pos).is_some();
        let has_accessible_site = site.is_some_and(|s| {
            !s.is_burned
                && ((is_inhabited(s.site_type)
                    && site_accessible_for_interaction(state, &player.id, s))
                    || (acts_as_magical_glade(s.site_type)
                        && site_accessible_for_recruitment_at(state, pos, s, &player.id)
                        && has_glade_recruitable_unit_in_offer(state)))
        });
        return has_accessible_site || camp_adjacent;
    }
    can_begin_interaction_at(state, player, pos, site)
}

/// Reputation cost modifier (negation of [`reputation_influence_bonus`]).
pub(crate) fn reputation_cost_modifier(reputation: i8) -> i32 {
    -reputation_influence_bonus(reputation)
}

/// Compute the unapplied blanket interaction influence bonus (reputation +
/// conquered city shield tokens) for `player_idx`, or `None` if already applied
/// this turn or the player is not at an inhabited site.
fn pending_interaction_bonus_with_rep_sign(
    state: &GameState,
    player_idx: usize,
    rep_sign: i32,
) -> Option<i32> {
    let player = &state.players[player_idx];

    if player
        .flags
        .contains(PlayerFlags::REPUTATION_BONUS_APPLIED_THIS_TURN)
    {
        return None;
    }

    let pos = player.position?;
    let hex_state = state.map.hexes.get(&pos.key())?;
    let camp = crate::volkare::conquered_volkare_camp_at_or_adjacent(state, pos);
    let has_inhabited_site = hex_state.site.as_ref().is_some_and(|s| {
        is_inhabited(s.site_type) && !state.scenario_config.is_destroyed_city(s.site_type)
    });

    if !has_inhabited_site && camp.is_none() {
        return None;
    }

    let rep_bonus = rep_sign * reputation_influence_bonus(effective_reputation(state, player_idx));
    let city_shield_bonus = hex_state
        .site
        .as_ref()
        .filter(|s| s.site_type == SiteType::City && s.is_conquered)
        .map_or(0, |_| {
            let anchor = crate::movement::city_anchor_coord(state, pos);
            state
                .map
                .hexes
                .get(&anchor.key())
                .map_or(0, |anchor_hex| {
                    anchor_hex
                        .shield_tokens
                        .iter()
                        .filter(|id| **id == player.id)
                        .count() as i32
                })
        });
    let camp_shield_bonus = camp.map_or(0, |c| {
        state
            .map
            .hexes
            .get(&c.coord.key())
            .map_or(0, |camp_hex| {
                camp_hex
                    .shield_tokens
                    .iter()
                    .filter(|id| **id == player.id)
                    .count() as i32
            })
    });

    Some(rep_bonus + city_shield_bonus + camp_shield_bonus)
}

/// Compute effective influence at a site, accounting for reputation bonus and
/// shield tokens on conquered cities.
///
/// If the reputation bonus has already been applied this turn (flag set),
/// returns the raw `influence_points`. Otherwise, adds the bonus that _would_
/// be applied at interaction time so enumeration and pre-validation agree.
pub(crate) fn compute_effective_influence(state: &GameState, player_idx: usize) -> u32 {
    effective_influence_with_rep_sign(state, player_idx, 1)
}

/// Like [`compute_effective_influence`], but with the reputation bonus/penalty
/// counted in reverse (used when recruiting Thugs). Shield bonuses are unaltered.
pub(crate) fn compute_reversed_rep_influence(state: &GameState, player_idx: usize) -> u32 {
    effective_influence_with_rep_sign(state, player_idx, -1)
}

fn effective_influence_with_rep_sign(state: &GameState, player_idx: usize, rep_sign: i32) -> u32 {
    let base = state.players[player_idx].influence_points;
    let Some(bonus) = pending_interaction_bonus_with_rep_sign(state, player_idx, rep_sign) else {
        return base;
    };
    (base as i32 + bonus).max(0) as u32
}

/// Apply the blanket reputation + shield-token influence bonus if it hasn't
/// been applied yet this turn. Must only be called after full transaction
/// validation has succeeded.
pub(crate) fn apply_interaction_bonus_if_needed(state: &mut GameState, player_idx: usize) {
    let Some(total_bonus) = pending_interaction_bonus_with_rep_sign(state, player_idx, 1) else {
        return;
    };

    let player = &mut state.players[player_idx];
    if total_bonus >= 0 {
        player.influence_points += total_bonus as u32;
    } else {
        player.influence_points = player
            .influence_points
            .saturating_sub((-total_bonus) as u32);
    }

    player
        .flags
        .insert(PlayerFlags::REPUTATION_BONUS_APPLIED_THIS_TURN);
}

// =============================================================================
// Shared site access & commerce context
// =============================================================================

/// Validated site context for a commerce/recruitment action.
pub(crate) struct CommerceSiteContext<'a> {
    pub coord: HexCoord,
    pub site: Option<&'a Site>,
    pub camp_adjacent: bool,
    pub effective_influence: u32,
}

/// Whether an inhabited site is accessible for general site interaction
/// (BeginInteraction / healing). Village/Monastery/RefugeeCamp are always
/// accessible; Keep/City require conquest; ownable Mage Towers require friendly ownership.
pub(crate) fn site_accessible_for_interaction(
    state: &GameState,
    player_id: &PlayerId,
    site: &Site,
) -> bool {
    match site.site_type {
        SiteType::Keep => {
            site.is_conquered && crate::movement::is_friendly_site(state, player_id, site)
        }
        SiteType::MageTower => {
            site.is_conquered
                && (!state.scenario_config.mage_towers_are_ownable
                    || crate::movement::is_friendly_site(state, player_id, site))
        }
        SiteType::City => site.is_conquered && !state.scenario_config.destroyed_cities,
        _ => true,
    }
}

/// Whether the current unit offer contains a unit recruitable at a Magical Glade
/// (or Hidden Valley, which acts as a Magical Glade).
pub(crate) fn has_glade_recruitable_unit_in_offer(state: &GameState) -> bool {
    state.offers.units.iter().any(|u| {
        get_unit(u.as_str())
            .is_some_and(|def| def.recruit_sites.contains(&RecruitSite::MagicalGlade))
    })
}

/// Whether the player can start an interaction window (`BeginInteraction`) at `pos` / `site`.
pub(crate) fn can_begin_interaction_at(
    state: &GameState,
    player: &PlayerState,
    pos: HexCoord,
    site: Option<&Site>,
) -> bool {
    let is_interacting = player.flags.contains(PlayerFlags::IS_INTERACTING);
    let is_healing = player
        .flags
        .contains(PlayerFlags::IS_PEACEFUL_MOMENT_HEALING);
    if is_interacting
        || is_healing
        || player
            .flags
            .contains(PlayerFlags::HAS_TAKEN_ACTION_THIS_TURN)
        || crate::legal_actions::utils::must_forfeit_or_announce(state, player)
        || crate::legal_actions::utils::all_wounds_blocks_turn(state, player)
    {
        return false;
    }
    let camp_adjacent = crate::volkare::conquered_volkare_camp_at_or_adjacent(state, pos).is_some();
    if let Some(site) = site {
        let site_supports_interaction = is_inhabited(site.site_type)
            || (acts_as_magical_glade(site.site_type)
                && site_accessible_for_recruitment_at(state, pos, site, &player.id)
                && has_glade_recruitable_unit_in_offer(state));
        if !site.is_burned
            && site_supports_interaction
            && site_accessible_for_interaction(state, &player.id, site)
        {
            return true;
        }
    }
    camp_adjacent
}

/// Validate preconditions for `LegalAction::BeginInteraction` and return the
/// effective site type for the `SiteInteractionStarted` event.
pub(crate) fn validate_begin_interaction(
    state: &GameState,
    player_idx: usize,
) -> Result<SiteType, String> {
    let ctx = validate_commerce_context(state, player_idx, "BeginInteraction")?;
    let player = &state.players[player_idx];
    if !can_begin_interaction_at(state, player, ctx.coord, ctx.site) {
        return Err("BeginInteraction: cannot begin interaction at this site".into());
    }
    let site_type = crate::movement::player_site_type(state, player_idx)
        .unwrap_or(SiteType::VolkaresCamp);
    Ok(site_type)
}

/// Common preconditions for all commerce and recruitment actions:
/// not in combat, not resting, not at X-space reputation (-7), and standing on a site
/// (or at/adjacent to a conquered Volkare's Camp).
fn validate_commerce_context<'a>(
    state: &'a GameState,
    player_idx: usize,
    action_name: &str,
) -> Result<CommerceSiteContext<'a>, String> {
    match non_reputation_interaction_block(state, player_idx, false) {
        Some(NonRepInteractionBlock::InCombat) => {
            return Err(format!("{action_name}: cannot interact during combat"));
        }
        Some(NonRepInteractionBlock::SharingNonExemptHex) => {
            return Err(format!(
                "{action_name}: cannot interact while sharing a non-exempt hex"
            ));
        }
        Some(NonRepInteractionBlock::Resting) => {
            return Err(format!(
                "{action_name}: cannot interact with locals while resting"
            ));
        }
        None => {}
    }
    let player = &state.players[player_idx];
    if is_blocked_by_x_space_reputation(state, player_idx) {
        return Err(format!("{action_name}: blocked by X-space reputation"));
    }

    let pos = player
        .position
        .ok_or_else(|| format!("{action_name}: no position"))?;
    let hex_state = state
        .map
        .hexes
        .get(&pos.key())
        .ok_or_else(|| format!("{action_name}: hex not found"))?;
    let camp_adjacent = crate::volkare::conquered_volkare_camp_at_or_adjacent(state, pos).is_some();
    let site = hex_state.site.as_ref();
    if site.is_none() && !camp_adjacent {
        return Err(format!("{action_name}: no site on hex"));
    }

    Ok(CommerceSiteContext {
        coord: pos,
        site,
        camp_adjacent,
        effective_influence: compute_effective_influence(state, player_idx),
    })
}

fn validate_site_commerce_context<'a>(
    state: &'a GameState,
    player_idx: usize,
    action_name: &str,
) -> Result<(&'a Site, CommerceSiteContext<'a>), String> {
    let ctx = validate_commerce_context(state, player_idx, action_name)?;
    let site = ctx
        .site
        .ok_or_else(|| format!("{action_name}: no site on hex"))?;
    Ok((site, ctx))
}

/// Healing cost per HP if this site is an accessible, unburned inhabited site that offers healing.
pub(crate) fn site_healing_cost_if_accessible(
    state: &GameState,
    player_id: &PlayerId,
    site: &Site,
) -> Option<u32> {
    if !is_inhabited(site.site_type)
        || !site_accessible_for_interaction(state, player_id, site)
        || site.is_burned
    {
        return None;
    }
    healing_cost(site.site_type)
}

/// Whether `site` supports Mage Tower spell purchases right now.
pub(crate) fn can_buy_spell_at_mage_tower(
    state: &GameState,
    site: &Site,
    player: &PlayerState,
) -> bool {
    site.site_type == SiteType::MageTower
        && site.is_conquered
        && (!state.scenario_config.mage_towers_are_ownable
            || crate::movement::is_friendly_site(state, &player.id, site))
        && !player
            .flags
            .contains(PlayerFlags::HAS_COMBATTED_THIS_TURN)
}

/// Whether `site` supports Monastery AA learning right now.
pub(crate) fn can_learn_aa_at_monastery(site: &Site) -> bool {
    site.site_type == SiteType::Monastery && !site.is_burned
}

/// Whether `site` at `pos` is a conquered, unburned City granting `expected_color` services
/// (checking both city colors for a Megapolis) and the player has not combatted this turn.
pub(crate) fn can_use_city_commerce_at(
    state: &GameState,
    pos: HexCoord,
    site: &Site,
    player: &PlayerState,
    expected_color: BasicManaColor,
) -> bool {
    if site.site_type != SiteType::City
        || !site.is_conquered
        || site.is_burned
        || player
            .flags
            .contains(PlayerFlags::HAS_COMBATTED_THIS_TURN)
    {
        return false;
    }
    let (c0, c1) = crate::movement::city_colors_at(state, pos);
    c0 == Some(expected_color) || c1 == Some(expected_color)
}

/// Whether the city at `pos` grants White City unit recruitment access (checks both
/// colors for a Megapolis).
pub(crate) fn has_white_city_access(state: &GameState, pos: HexCoord) -> bool {
    let (c0, c1) = crate::movement::city_colors_at(state, pos);
    c0 == Some(BasicManaColor::White) || c1 == Some(BasicManaColor::White)
}

// =============================================================================
// Validated transaction plans — Site healing & commerce
// =============================================================================

/// Validated hero wound healing transaction (`InteractSite`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct HeroHealPlan {
    pub healing: u32,
    pub total_cost: u32,
}

/// Validated unit healing-at-site transaction (`HealUnitAtSite`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct UnitSiteHealPlan {
    pub unit_idx: usize,
    pub pool_used: u32,
    pub influence_cost: u32,
}

/// Validated spell purchase transaction (`BuySpell`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct SpellPurchasePlan {
    pub offer_index: usize,
    pub influence_cost: u32,
    pub mana_color: BasicManaColor,
}

/// Validated offer card purchase transaction (`LearnAdvancedAction`, `BuyCityAdvancedAction`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct OfferCardPurchasePlan {
    pub offer_index: usize,
    pub influence_cost: u32,
}

/// Compute the maximum number of hero hand wounds healable at `site`.
pub(crate) fn max_hero_healing_at_site(
    player: &PlayerState,
    cost_per_wound: u32,
    effective_influence: u32,
) -> u32 {
    let wounds_in_hand = player
        .hand
        .iter()
        .filter(|c| c.as_str() == CARD_WOUND)
        .count() as u32;
    effective_influence
        .checked_div(cost_per_wound)
        .map_or(wounds_in_hand, |q| q.min(wounds_in_hand))
}

/// Compute `(pool_used, influence_cost)` to heal one wound on `unit` at a site
/// charging `cost_per_hp` influence per healing point.
pub(crate) fn unit_site_heal_payment(
    player: &PlayerState,
    unit: &PlayerUnit,
    cost_per_hp: u32,
) -> (u32, u32) {
    let needed_hp = unit.level as u32;
    let pool_used = player.healing_points.min(needed_hp);
    let hp_to_buy = needed_hp - pool_used;
    let influence_cost = hp_to_buy * cost_per_hp;
    (pool_used, influence_cost)
}

/// Enumerate `BuySpell` actions for the current spell offer.
/// Shared by conquered Mage Tower and conquered Blue City.
pub(crate) fn enumerate_spell_purchases(
    state: &GameState,
    player_idx: usize,
    effective_influence: u32,
    actions: &mut Vec<LegalAction>,
) {
    if effective_influence < SPELL_PURCHASE_COST {
        return;
    }
    for (idx, card_id) in state.offers.spells.iter().enumerate() {
        if let Some(color) = get_spell_color(card_id.as_str()) {
            if can_afford_basic_mana(state, player_idx, color) {
                actions.push(LegalAction::BuySpell {
                    card_id: card_id.clone(),
                    offer_index: idx,
                    mana_color: color,
                });
            }
        }
    }
}

/// Validate `InteractSite { healing }` before mutating state or undo stack.
pub(crate) fn validate_interact_site(
    state: &GameState,
    player_idx: usize,
    healing: u32,
) -> Result<HeroHealPlan, String> {
    if healing == 0 {
        return Err("InteractSite: healing amount must be > 0".into());
    }

    let (site, ctx) = validate_site_commerce_context(state, player_idx, "InteractSite")?;
    let cost_per_wound =
        site_healing_cost_if_accessible(state, &state.players[player_idx].id, site)
        .ok_or_else(|| "InteractSite: site is not accessible for healing".to_string())?;

    let player = &state.players[player_idx];
    let wounds_in_hand = player
        .hand
        .iter()
        .filter(|c| c.as_str() == CARD_WOUND)
        .count() as u32;
    if wounds_in_hand < healing {
        return Err("InteractSite: not enough wounds in hand".into());
    }

    let total_cost = healing
        .checked_mul(cost_per_wound)
        .ok_or_else(|| "InteractSite: healing cost overflow".to_string())?;
    if ctx.effective_influence < total_cost {
        return Err("InteractSite: not enough influence".into());
    }

    Ok(HeroHealPlan {
        healing,
        total_cost,
    })
}

/// Validate `HealUnitAtSite` before mutating state or undo stack.
pub(crate) fn validate_heal_unit_at_site(
    state: &GameState,
    player_idx: usize,
    unit_instance_id: &UnitInstanceId,
) -> Result<UnitSiteHealPlan, String> {
    let (site, ctx) = validate_site_commerce_context(state, player_idx, "HealUnitAtSite")?;
    let cost_per_hp =
        site_healing_cost_if_accessible(state, &state.players[player_idx].id, site)
        .ok_or_else(|| "HealUnitAtSite: site is not accessible for healing".to_string())?;

    let player = &state.players[player_idx];
    let unit_idx = player
        .units
        .iter()
        .position(|u| u.instance_id == *unit_instance_id)
        .ok_or_else(|| "HealUnitAtSite: unit not found".to_string())?;

    let unit = &player.units[unit_idx];
    if !unit.wounded {
        return Err("HealUnitAtSite: unit is not wounded".into());
    }

    let (pool_used, influence_cost) = unit_site_heal_payment(player, unit, cost_per_hp);
    if ctx.effective_influence < influence_cost {
        return Err("HealUnitAtSite: not enough influence".into());
    }

    Ok(UnitSiteHealPlan {
        unit_idx,
        pool_used,
        influence_cost,
    })
}

/// Validate `BuySpell` before mutating state or undo stack.
pub(crate) fn validate_buy_spell(
    state: &GameState,
    player_idx: usize,
    card_id: &CardId,
    offer_index: usize,
    mana_color: BasicManaColor,
) -> Result<SpellPurchasePlan, String> {
    let (site, ctx) = validate_site_commerce_context(state, player_idx, "BuySpell")?;
    let player = &state.players[player_idx];

    if !can_buy_spell_at_mage_tower(state, site, player)
        && !can_use_city_commerce_at(state, ctx.coord, site, player, BasicManaColor::Blue)
    {
        return Err("BuySpell: site does not allow buying spells".into());
    }

    if ctx.effective_influence < SPELL_PURCHASE_COST {
        return Err("BuySpell: insufficient influence".into());
    }

    if state.offers.spells.get(offer_index) != Some(card_id) {
        return Err(format!(
            "BuySpell: card '{}' not found in spell offer at index {}",
            card_id.as_str(),
            offer_index
        ));
    }

    let expected_color = get_spell_color(card_id.as_str())
        .ok_or_else(|| format!("BuySpell: unknown spell '{}'", card_id.as_str()))?;
    if expected_color != mana_color {
        return Err(format!(
            "BuySpell: mana color {:?} does not match spell '{}' color {:?}",
            mana_color,
            card_id.as_str(),
            expected_color
        ));
    }

    if !can_afford_basic_mana(state, player_idx, mana_color) {
        return Err("BuySpell: cannot afford mana cost".into());
    }

    Ok(SpellPurchasePlan {
        offer_index,
        influence_cost: SPELL_PURCHASE_COST,
        mana_color,
    })
}

/// Validate `LearnAdvancedAction` (Monastery) before mutating state or undo stack.
pub(crate) fn validate_learn_advanced_action(
    state: &GameState,
    player_idx: usize,
    card_id: &CardId,
    offer_index: usize,
) -> Result<OfferCardPurchasePlan, String> {
    let (site, ctx) = validate_site_commerce_context(state, player_idx, "LearnAA")?;
    if !can_learn_aa_at_monastery(site) {
        return Err("LearnAA: site does not allow learning monastery advanced actions".into());
    }

    if ctx.effective_influence < MONASTERY_AA_PURCHASE_COST {
        return Err("LearnAA: insufficient influence".into());
    }

    if state.offers.monastery_advanced_actions.get(offer_index) != Some(card_id) {
        return Err(format!(
            "LearnAA: card '{}' not found in monastery offer at index {}",
            card_id.as_str(),
            offer_index
        ));
    }

    Ok(OfferCardPurchasePlan {
        offer_index,
        influence_cost: MONASTERY_AA_PURCHASE_COST,
    })
}

/// Validate `BuyCityAdvancedAction` (Green City) before mutating state or undo stack.
pub(crate) fn validate_buy_city_advanced_action(
    state: &GameState,
    player_idx: usize,
    card_id: &CardId,
    offer_index: usize,
) -> Result<OfferCardPurchasePlan, String> {
    let (site, ctx) = validate_site_commerce_context(state, player_idx, "BuyCityAA")?;
    let player = &state.players[player_idx];

    if !can_use_city_commerce_at(state, ctx.coord, site, player, BasicManaColor::Green) {
        return Err("BuyCityAA: site does not allow green city AA purchases".into());
    }

    if ctx.effective_influence < CITY_AA_PURCHASE_COST {
        return Err("BuyCityAA: insufficient influence".into());
    }

    if state.offers.advanced_actions.get(offer_index) != Some(card_id) {
        return Err(format!(
            "BuyCityAA: card '{}' not found in advanced action offer at index {}",
            card_id.as_str(),
            offer_index
        ));
    }

    Ok(OfferCardPurchasePlan {
        offer_index,
        influence_cost: CITY_AA_PURCHASE_COST,
    })
}

/// Validated plan for `BuyLearningAdvancedAction`.
pub(crate) struct LearningPurchasePlan {
    pub(crate) offer_index: usize,
    pub(crate) influence_cost: u32,
    pub(crate) destination: LearningDestination,
    pub(crate) modifier_id: ModifierId,
}

/// Whether `player_idx` currently has any active `LearningDiscount` modifier.
pub(crate) fn has_active_learning_discount(state: &GameState, player_idx: usize) -> bool {
    let player_id = &state.players[player_idx].id;
    state.active_modifiers.iter().any(|m| {
        matches!(m.effect, ModifierEffect::LearningDiscount { .. })
            && crate::modifiers::modifier_applies_to_player(m, player_id)
    })
}

fn can_use_learning_discount_now(state: &GameState, player_idx: usize) -> Result<(), String> {
    if state.phase != GamePhase::Round
        || state.game_ended
        || state.round_phase != RoundPhase::PlayerTurns
    {
        return Err("BuyLearningAA: not during player turns".into());
    }
    if !crate::legal_actions::is_active_player(state, player_idx) {
        return Err("BuyLearningAA: not active player".into());
    }
    if crate::pvp::is_in_any_combat(state) {
        return Err("BuyLearningAA: cannot buy during combat".into());
    }
    let player = &state.players[player_idx];
    if player.flags.intersects(
        PlayerFlags::IS_RESTING | PlayerFlags::HAS_RESTED_THIS_TURN | PlayerFlags::KNOCKED_OUT,
    ) {
        return Err("BuyLearningAA: cannot buy while resting or knocked out".into());
    }
    if player.maze_entry.is_some() {
        return Err("BuyLearningAA: cannot buy during maze entry".into());
    }
    Ok(())
}

/// Enumerate deduplicated `BuyLearningAdvancedAction` actions for `player_idx`.
pub(crate) fn enumerate_learning_advanced_actions(
    state: &GameState,
    player_idx: usize,
    actions: &mut Vec<LegalAction>,
) {
    if state.offers.advanced_actions.is_empty()
        || can_use_learning_discount_now(state, player_idx).is_err()
    {
        return;
    }
    let raw_influence = state.players[player_idx].influence_points;
    for destination in [LearningDestination::Discard, LearningDestination::Hand] {
        if crate::modifiers::find_learning_discount_modifier(
            state,
            player_idx,
            destination,
            Some(raw_influence),
        )
        .is_some()
        {
            for (offer_index, card_id) in state.offers.advanced_actions.iter().enumerate() {
                actions.push(LegalAction::BuyLearningAdvancedAction {
                    card_id: card_id.clone(),
                    offer_index,
                    destination,
                });
            }
        }
    }
}

/// Validate `BuyLearningAdvancedAction` before mutating state or undo stack.
pub(crate) fn validate_buy_learning_advanced_action(
    state: &GameState,
    player_idx: usize,
    card_id: &CardId,
    offer_index: usize,
    destination: LearningDestination,
) -> Result<LearningPurchasePlan, String> {
    can_use_learning_discount_now(state, player_idx)?;

    if state.offers.advanced_actions.get(offer_index) != Some(card_id) {
        return Err(format!(
            "BuyLearningAA: card '{}' not found in advanced action offer at index {}",
            card_id.as_str(),
            offer_index
        ));
    }

    let raw_influence = state.players[player_idx].influence_points;
    let Some((modifier_id, influence_cost)) = crate::modifiers::find_learning_discount_modifier(
        state,
        player_idx,
        destination,
        Some(raw_influence),
    ) else {
        return Err("BuyLearningAA: no affordable matching LearningDiscount modifier active".into());
    };

    Ok(LearningPurchasePlan {
        offer_index,
        influence_cost,
        destination,
        modifier_id,
    })
}

/// Validate `BuyCityAdvancedActionFromDeck` (Green City blind draw).
pub(crate) fn validate_buy_city_aa_from_deck(
    state: &GameState,
    player_idx: usize,
) -> Result<u32, String> {
    let (site, ctx) = validate_site_commerce_context(state, player_idx, "BuyCityAAFromDeck")?;
    let player = &state.players[player_idx];

    if !can_use_city_commerce_at(state, ctx.coord, site, player, BasicManaColor::Green) {
        return Err("BuyCityAAFromDeck: site does not allow green city AA purchases".into());
    }

    if ctx.effective_influence < CITY_AA_PURCHASE_COST {
        return Err("BuyCityAAFromDeck: insufficient influence".into());
    }

    if state.decks.advanced_action_deck.is_empty() {
        return Err("BuyCityAAFromDeck: AA deck empty".into());
    }

    Ok(CITY_AA_PURCHASE_COST)
}

/// Validate `BuyArtifact` (Red City).
pub(crate) fn validate_buy_artifact(state: &GameState, player_idx: usize) -> Result<u32, String> {
    let (site, ctx) = validate_site_commerce_context(state, player_idx, "BuyArtifact")?;
    let player = &state.players[player_idx];

    if !can_use_city_commerce_at(state, ctx.coord, site, player, BasicManaColor::Red) {
        return Err("BuyArtifact: site does not allow red city artifact purchases".into());
    }

    if ctx.effective_influence < CITY_ARTIFACT_PURCHASE_COST {
        return Err("BuyArtifact: insufficient influence".into());
    }

    if !crate::setup::has_available_artifacts(&state.decks) {
        return Err("BuyArtifact: artifact deck empty".into());
    }

    Ok(CITY_ARTIFACT_PURCHASE_COST)
}

/// Validate `AddEliteToOffer` (White City).
pub(crate) fn validate_add_elite_to_offer(
    state: &GameState,
    player_idx: usize,
) -> Result<u32, String> {
    let (site, ctx) = validate_site_commerce_context(state, player_idx, "AddEliteToOffer")?;
    let player = &state.players[player_idx];

    if !can_use_city_commerce_at(state, ctx.coord, site, player, BasicManaColor::White) {
        return Err("AddEliteToOffer: site does not allow white city elite addition".into());
    }

    if ctx.effective_influence < CITY_ELITE_UNIT_COST {
        return Err("AddEliteToOffer: insufficient influence".into());
    }

    if state.decks.elite_unit_deck.is_empty() {
        return Err("AddEliteToOffer: elite unit deck empty".into());
    }

    Ok(CITY_ELITE_UNIT_COST)
}

/// Validate `AddRegularUnitToOffer` (at or adjacent to conquered Volkare's Camp, #499).
pub(crate) fn validate_add_regular_unit_to_offer(
    state: &GameState,
    player_idx: usize,
) -> Result<u32, String> {
    let ctx = validate_commerce_context(state, player_idx, "AddRegularUnitToOffer")?;
    let player = &state.players[player_idx];
    if !player.flags.contains(PlayerFlags::IS_INTERACTING) {
        return Err("AddRegularUnitToOffer: must be interacting".into());
    }
    if !ctx.camp_adjacent {
        return Err(
            "AddRegularUnitToOffer: not at or adjacent to a conquered Volkare's Camp".into(),
        );
    }
    let cost = mk_data::sites::VOLKARE_CAMP_REGULAR_UNIT_COST;
    if ctx.effective_influence < cost {
        return Err("AddRegularUnitToOffer: insufficient influence".into());
    }
    if state.decks.unit_deck.is_empty() {
        return Err("AddRegularUnitToOffer: unit deck empty".into());
    }
    Ok(cost)
}

// =============================================================================
// Shared unit recruitment eligibility, costing, and validation
// =============================================================================

/// Map a `SiteType` to a `RecruitSite`. Returns `None` if recruitment is not possible.
pub(crate) fn site_type_to_recruit_site(site_type: SiteType) -> Option<RecruitSite> {
    match site_type {
        SiteType::Village => Some(RecruitSite::Village),
        SiteType::Keep => Some(RecruitSite::Keep),
        SiteType::MageTower => Some(RecruitSite::MageTower),
        SiteType::Monastery => Some(RecruitSite::Monastery),
        SiteType::City => Some(RecruitSite::City),
        SiteType::RefugeeCamp => Some(RecruitSite::Camp),
        SiteType::MagicalGlade | SiteType::HiddenValley => Some(RecruitSite::MagicalGlade),
        _ => None,
    }
}

pub(crate) fn site_accessible_for_recruitment_at(
    state: &GameState,
    coord: HexCoord,
    site: &Site,
    player_id: &PlayerId,
) -> bool {
    !crate::liberation::is_location_unliberated(state, coord)
        && !state.scenario_config.is_destroyed_city(site.site_type)
        && site_accessible_for_recruitment(state, site, player_id)
}

/// Whether `site` is accessible for unit recruitment by `player_id`.
pub(crate) fn site_accessible_for_recruitment(
    state: &GameState,
    site: &Site,
    player_id: &PlayerId,
) -> bool {
    if site.is_burned {
        return false;
    }
    match site.site_type {
        SiteType::Village
        | SiteType::RefugeeCamp
        | SiteType::MagicalGlade
        | SiteType::HiddenValley => true,
        SiteType::Keep => {
            site.is_conquered && crate::movement::is_friendly_site(state, player_id, site)
        }
        SiteType::MageTower => {
            site.is_conquered
                && (!state.scenario_config.mage_towers_are_ownable
                    || crate::movement::is_friendly_site(state, player_id, site))
        }
        SiteType::City => site.is_conquered && !state.scenario_config.destroyed_cities,
        SiteType::Monastery => !site.is_burned,
        _ => false,
    }
}

/// Tiered cost modifier for Refugee Camp recruitment.
/// Village units: +0, Keep/MageTower/Monastery: +1, City-only: +3.
pub(crate) fn refugee_camp_cost_modifier(unit: &UnitDefinition) -> i32 {
    if unit.recruit_sites.contains(&RecruitSite::Village) {
        return 0;
    }
    if unit.recruit_sites.contains(&RecruitSite::Keep)
        || unit.recruit_sites.contains(&RecruitSite::MageTower)
        || unit.recruit_sites.contains(&RecruitSite::Monastery)
    {
        return 1;
    }
    if unit.recruit_sites.contains(&RecruitSite::City) {
        return 3;
    }
    0
}

/// Check if a unit can be recruited at the given site.
///
/// When `cross_recruit_keep_village_and_tower_monastery` is true (Conquer and Hold),
/// Village units may also be recruited at Keeps and Monastery units at Mage Towers.
pub(crate) fn unit_available_at_site(
    unit: &UnitDefinition,
    recruit_site: RecruitSite,
    city_color: Option<BasicManaColor>,
    cross_recruit_keep_village_and_tower_monastery: bool,
) -> bool {
    match recruit_site {
        RecruitSite::Camp => true,
        RecruitSite::MagicalGlade => unit.recruit_sites.contains(&RecruitSite::MagicalGlade),
        RecruitSite::City => {
            if city_color == Some(BasicManaColor::White) {
                return true;
            }
            unit.recruit_sites.contains(&recruit_site)
        }
        RecruitSite::Keep if cross_recruit_keep_village_and_tower_monastery => {
            unit.recruit_sites.contains(&RecruitSite::Keep)
                || unit.recruit_sites.contains(&RecruitSite::Village)
        }
        RecruitSite::MageTower if cross_recruit_keep_village_and_tower_monastery => {
            unit.recruit_sites.contains(&RecruitSite::MageTower)
                || unit.recruit_sites.contains(&RecruitSite::Monastery)
        }
        _ => unit.recruit_sites.contains(&recruit_site),
    }
}

/// Check whether Heroes/Thugs exclusion blocks recruiting `unit_id`.
pub(crate) fn violates_hero_thug_exclusion(unit_id: &str, units_recruited: &[UnitId]) -> bool {
    if is_hero_unit(unit_id) {
        return units_recruited.iter().any(|id| id.as_str() == UNIT_THUGS);
    }
    if unit_id == UNIT_THUGS {
        return units_recruited.iter().any(|id| is_hero_unit(id.as_str()));
    }
    false
}

/// Number of `CARD_BANNER_OF_COMMAND` banners currently attached to `player`'s units.
pub(crate) fn attached_banner_of_command_count(player: &PlayerState) -> usize {
    player
        .attached_banners
        .iter()
        .filter(|b| b.banner_id.as_str() == CARD_BANNER_OF_COMMAND)
        .count()
}

/// Whether `player` has an unattached `CARD_BANNER_OF_COMMAND` sitting in `play_area`
/// (after playing its Basic effect this turn).
pub(crate) fn has_unattached_banner_of_command_in_play_area(player: &PlayerState) -> bool {
    player
        .play_area
        .iter()
        .any(|c| c.as_str() == CARD_BANNER_OF_COMMAND)
}

/// Normal (non-Bonds of Loyalty) command slots for `player` (level slots + attached Banner of Command).
pub(crate) fn normal_command_slots(player: &PlayerState) -> usize {
    get_level_stats(player.level).command_slots as usize + attached_banner_of_command_count(player)
}

/// Count of `player`'s units occupying normal (non-Bonds of Loyalty) command slots.
pub(crate) fn normal_units_used(player: &PlayerState) -> usize {
    let bonds_occupied = has_bonds_of_loyalty(player) && player.bonds_of_loyalty_unit_instance_id.is_some();
    player.units.len().saturating_sub(usize::from(bonds_occupied))
}

/// Effective command slot count for `player` (includes attached Banner of Command and Bonds of Loyalty +1 slots).
pub(crate) fn player_command_slots(player: &PlayerState) -> usize {
    let mut command_slots = normal_command_slots(player);
    if has_bonds_of_loyalty(player) {
        command_slots += 1;
    }
    command_slots
}

/// Whether the player possesses Norowas's Bonds of Loyalty skill.
pub(crate) fn has_bonds_of_loyalty(player: &PlayerState) -> bool {
    player
        .skills
        .iter()
        .any(|s| s.as_str() == SKILL_NOROWAS_BONDS_OF_LOYALTY)
}

/// Availability of normal vs. Bonds of Loyalty command slots for recruitment.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct RecruitSlotAvailability {
    pub has_normal_slot: bool,
    pub has_bonds_slot: bool,
}

/// Determine whether `player` has an open normal Command slot and/or an open
/// Bonds of Loyalty Command slot.
///
/// Unconditional invariant: `(has_normal_slot || has_bonds_slot) == (player.units.len() < player_command_slots(player))`.
pub(crate) fn recruit_slot_availability(player: &PlayerState) -> RecruitSlotAvailability {
    if player.units.len() >= player_command_slots(player) {
        return RecruitSlotAvailability {
            has_normal_slot: false,
            has_bonds_slot: false,
        };
    }
    let normal_slots = normal_command_slots(player);
    let has_bonds = has_bonds_of_loyalty(player);
    let bonds_occupied = has_bonds && player.bonds_of_loyalty_unit_instance_id.is_some();
    let has_bonds_slot = has_bonds && !bonds_occupied;
    let has_normal_slot = normal_units_used(player) < normal_slots;
    RecruitSlotAvailability {
        has_normal_slot,
        has_bonds_slot,
    }
}

/// Like `recruit_slot_availability`, but also allows a `RecruitUnit` into the temporary
/// slot offered by an unattached `CARD_BANNER_OF_COMMAND` in `play_area` (auto-binding it
/// on recruitment when normal slots are full).
pub(crate) fn recruit_slot_availability_with_play_area_banner(
    player: &PlayerState,
) -> RecruitSlotAvailability {
    let mut slots = recruit_slot_availability(player);
    if !slots.has_normal_slot
        && !player.units.is_full()
        && !player.attached_banners.is_full()
        && has_unattached_banner_of_command_in_play_area(player)
    {
        slots.has_normal_slot = true;
    }
    slots
}

/// Bind `inst_id` to the Bonds of Loyalty slot when `player` has exceeded their
/// normal command slots (level + attached Banner of Command) and the Bonds slot is currently empty.
pub(crate) fn maybe_bind_overflow_to_bonds_slot(
    player: &mut PlayerState,
    inst_id: mk_types::ids::UnitInstanceId,
) {
    if player.bonds_of_loyalty_unit_instance_id.is_none()
        && has_bonds_of_loyalty(player)
        && player.units.len() > normal_command_slots(player)
    {
        player.bonds_of_loyalty_unit_instance_id = Some(inst_id);
    }
}

/// Indices of `player.units` eligible to be disbanded first during `FreeRecruit` at Command limit:
/// excludes the Bonds of Loyalty unit and any unit whose attached `CARD_BANNER_OF_COMMAND`
/// provides the slot needed so that disbanding it would leave zero open slots.
pub(crate) fn disbandable_unit_indices_for_free_recruit(player: &PlayerState) -> Vec<usize> {
    let current_slots = player_command_slots(player);
    let current_units = player.units.len();
    player
        .units
        .iter()
        .enumerate()
        .filter_map(|(idx, unit)| {
            if player.bonds_of_loyalty_unit_instance_id.as_ref() == Some(&unit.instance_id) {
                return None;
            }
            let lost_slots = player
                .attached_banners
                .iter()
                .filter(|b| {
                    b.unit_instance_id == unit.instance_id
                        && b.banner_id.as_str() == CARD_BANNER_OF_COMMAND
                })
                .count();
            let slots_after = current_slots.saturating_sub(lost_slots);
            (current_units.saturating_sub(1) < slots_after).then_some(idx)
        })
        .collect()
}

/// Whether `CARD_BANNER_OF_COMMAND` may be assigned to `unit_instance_id` (only units
/// recruited during the current turn are eligible).
pub(crate) fn can_assign_banner_of_command_to_unit(
    player: &PlayerState,
    unit_instance_id: &UnitInstanceId,
) -> bool {
    player
        .units_recruited_this_turn
        .iter()
        .any(|id| id == unit_instance_id)
}

/// Whether replacing every banner currently attached to `unit_instance_id` leaves enough
/// command slots for `player.units` (prevents displacing `CARD_BANNER_OF_COMMAND` at limit).
pub(crate) fn banner_replacement_keeps_command_limit(
    player: &PlayerState,
    unit_instance_id: &UnitInstanceId,
) -> bool {
    let lost_slots = player
        .attached_banners
        .iter()
        .filter(|b| {
            b.unit_instance_id == *unit_instance_id
                && b.banner_id.as_str() == CARD_BANNER_OF_COMMAND
        })
        .count();
    if lost_slots == 0 {
        return true;
    }
    let slots_after = player_command_slots(player).saturating_sub(lost_slots);
    player.units.len() <= slots_after
}

/// Check if a unit can be recruited at `recruit_site` and/or via an adjacent
/// conquered Volkare's Camp (`Keep` or `Village` units, #499).
pub(crate) fn unit_available_at_camp_or_site(
    unit: &UnitDefinition,
    recruit_site: Option<RecruitSite>,
    city_color: Option<BasicManaColor>,
    cross_recruit_keep_village_and_tower_monastery: bool,
    camp_adjacent: bool,
) -> bool {
    if camp_adjacent
        && (unit.recruit_sites.contains(&RecruitSite::Keep)
            || unit.recruit_sites.contains(&RecruitSite::Village))
    {
        return true;
    }
    recruit_site.is_some_and(|rs| {
        unit_available_at_site(
            unit,
            rs,
            city_color,
            cross_recruit_keep_village_and_tower_monastery,
        )
    })
}

/// Compute the influence cost to recruit `unit` at `site` (`recruit_site`),
/// given the player's `effective_influence` (which already accounts for any
/// unapplied blanket reputation + city/camp shield bonus).
#[cfg(test)]
pub(crate) fn compute_unit_recruit_cost(
    state: &GameState,
    player_idx: usize,
    site: &Site,
    recruit_site: RecruitSite,
    unit: &UnitDefinition,
    effective_influence: u32,
    use_bonds_of_loyalty: bool,
) -> u32 {
    compute_camp_or_site_recruit_cost_options(
        state,
        player_idx,
        Some(site),
        Some(recruit_site),
        unit,
        effective_influence,
        use_bonds_of_loyalty,
    )[0]
    .influence_cost
}

/// One legal pricing option for recruiting a unit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct RecruitCostOption {
    pub influence_cost: u32,
    /// Non-zero reputation penalty shown on `LegalAction::RecruitUnit` when
    /// opting into a penalizing `RecruitDiscount` modifier (`reputation_change < 0`).
    pub reputation_penalty: i32,
    pub consumed_recruit_discount: Option<(ModifierId, i32)>,
}

/// Return the first non-penalizing (`reputation_change >= 0`) and first penalizing
/// (`reputation_change < 0`) active `RecruitDiscount` modifiers with `discount > 0`
/// applicable to `player_id`.
pub(crate) fn active_recruit_discounts(
    state: &GameState,
    player_id: &PlayerId,
) -> ArrayVec<(ModifierId, u32, i32), 2> {
    let mut non_penalizing = None;
    let mut penalizing = None;
    for m in crate::modifiers::modifiers_for_in_state(
        state,
        crate::modifiers::ModifierTarget::Player(player_id),
    ) {
        if let ModifierEffect::RecruitDiscount {
            discount,
            reputation_change,
        } = m.effect
        {
            if discount == 0 {
                continue;
            }
            if reputation_change >= 0 && non_penalizing.is_none() {
                non_penalizing = Some((m.id.clone(), discount, reputation_change));
            } else if reputation_change < 0 && penalizing.is_none() {
                penalizing = Some((m.id.clone(), discount, reputation_change));
            }
            if non_penalizing.is_some() && penalizing.is_some() {
                break;
            }
        }
    }
    let mut result = ArrayVec::new();
    if let Some(entry) = non_penalizing {
        result.push(entry);
    }
    if let Some(entry) = penalizing {
        result.push(entry);
    }
    result
}

/// Compute all legal pricing options for recruiting `unit`:
/// - Index 0 is always the non-penalizing option (auto-applying the first active
///   `RecruitDiscount` with `discount > 0 && reputation_change >= 0`, if any).
/// - If an active penalizing `RecruitDiscount` (`discount > 0 && reputation_change < 0`)
///   strictly lowers cost below index 0, index 1 offers that opt-in discounted option.
///
/// Bonds of Loyalty (-5) is applied first; if the pre-discount cost is already `0`,
/// no `RecruitDiscount` modifier is applied or consumed.
pub(crate) fn compute_camp_or_site_recruit_cost_options(
    state: &GameState,
    player_idx: usize,
    site: Option<&Site>,
    recruit_site: Option<RecruitSite>,
    unit: &UnitDefinition,
    effective_influence: u32,
    use_bonds_of_loyalty: bool,
) -> ArrayVec<RecruitCostOption, 2> {
    let player = &state.players[player_idx];
    let has_recruited_hero = player
        .units_recruited_this_interaction
        .iter()
        .any(|id| is_hero_unit(id.as_str()));
    let is_glade = site.is_some_and(|s| acts_as_magical_glade(s.site_type));
    let rep_bonus_applied = player
        .flags
        .contains(PlayerFlags::REPUTATION_BONUS_APPLIED_THIS_TURN);

    let base_cost = unit.influence_cost as i32;

    // Per-unit reputation delta: blanket reputation bonus is already included
    // in effective_influence, so we only need the Heroes/Thugs delta here.
    let rep_delta = if is_glade {
        0
    } else {
        let base_mod = reputation_cost_modifier(effective_reputation(state, player_idx));
        if unit.reversed_reputation && base_mod != 0 && !rep_bonus_applied {
            // Thugs, bonus not yet applied: the blanket bonus (clamped at 0)
            // is applied before payment, so charge exactly what leaves the
            // player with `reversed_effective - base_cost` influence.
            let applied = effective_influence as i32;
            let reversed = compute_reversed_rep_influence(state, player_idx) as i32;
            applied - reversed
        } else if unit.reversed_reputation && base_mod != 0 {
            // Thugs, bonus already baked into influence_points: undo it and
            // apply the reversed amount.
            -2 * base_mod
        } else if is_hero_unit(unit.id) && !has_recruited_hero {
            // Heroes: add 1x more on top of the blanket bonus
            base_mod
        } else {
            0
        }
    };

    let camp_mod = if recruit_site == Some(RecruitSite::Camp) {
        refugee_camp_cost_modifier(unit)
    } else {
        0
    };

    let mut total_cost = (base_cost + rep_delta + camp_mod).max(0) as u32;

    // Bonds of Loyalty: -5 influence when recruiting into the Bonds command slot
    if use_bonds_of_loyalty {
        total_cost = total_cost.saturating_sub(5);
    }

    let mut options = ArrayVec::new();
    if total_cost == 0 {
        options.push(RecruitCostOption {
            influence_cost: 0,
            reputation_penalty: 0,
            consumed_recruit_discount: None,
        });
        return options;
    }

    let mut non_penalizing = None;
    let mut penalizing = None;
    for (mod_id, discount, reputation_change) in active_recruit_discounts(state, &player.id) {
        if reputation_change >= 0 {
            non_penalizing = Some((mod_id, discount, reputation_change));
        } else {
            penalizing = Some((mod_id, discount, reputation_change));
        }
    }

    let base_option = match non_penalizing {
        Some((mod_id, discount, reputation_change)) => RecruitCostOption {
            influence_cost: total_cost.saturating_sub(discount),
            reputation_penalty: 0,
            consumed_recruit_discount: Some((mod_id, reputation_change)),
        },
        None => RecruitCostOption {
            influence_cost: total_cost,
            reputation_penalty: 0,
            consumed_recruit_discount: None,
        },
    };
    let base_cost_after_auto = base_option.influence_cost;
    options.push(base_option);

    if let Some((mod_id, discount, reputation_change)) = penalizing {
        let discounted_cost = total_cost.saturating_sub(discount);
        if discounted_cost < base_cost_after_auto {
            options.push(RecruitCostOption {
                influence_cost: discounted_cost,
                reputation_penalty: reputation_change,
                consumed_recruit_discount: Some((mod_id, reputation_change)),
            });
        }
    }

    options
}

/// Input fields for validating and executing a `LegalAction::RecruitUnit`.
#[derive(Debug, Clone, Copy)]
pub(crate) struct RecruitUnitRequest<'a> {
    pub unit_id: &'a UnitId,
    pub offer_index: usize,
    pub influence_cost: u32,
    pub use_bonds_of_loyalty: bool,
    pub discount_reputation_penalty: i32,
    pub mana_color: Option<BasicManaColor>,
}

/// Validated unit recruitment transaction (`RecruitUnit`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct RecruitUnitPlan {
    pub offer_index: usize,
    pub influence_cost: u32,
    pub level: u8,
    pub use_bonds_of_loyalty: bool,
    pub consumed_recruit_discount: Option<(ModifierId, i32)>,
    pub mana_token_color: Option<BasicManaColor>,
}

/// Validate `RecruitUnit` before mutating state or undo stack.
pub(crate) fn validate_recruit_unit(
    state: &GameState,
    player_idx: usize,
    req: RecruitUnitRequest<'_>,
) -> Result<RecruitUnitPlan, String> {
    let RecruitUnitRequest {
        unit_id,
        offer_index,
        influence_cost: expected_cost,
        use_bonds_of_loyalty,
        discount_reputation_penalty,
        mana_color,
    } = req;
    let ctx = validate_commerce_context(state, player_idx, "RecruitUnit")?;
    if crate::modifiers::is_rule_active(state, player_idx, RuleOverride::CannotRecruit) {
        return Err("RecruitUnit: cannot recruit units this turn".into());
    }
    let player = &state.players[player_idx];

    let recruit_site = ctx
        .site
        .filter(|s| site_accessible_for_recruitment_at(state, ctx.coord, s, &player.id))
        .and_then(|s| site_type_to_recruit_site(s.site_type));

    if recruit_site.is_none() && !ctx.camp_adjacent {
        return Err("RecruitUnit: site does not allow recruitment".into());
    }

    let slots = recruit_slot_availability_with_play_area_banner(player);
    if !slots.has_normal_slot && !slots.has_bonds_slot {
        return Err("RecruitUnit: command limit reached".into());
    }
    if use_bonds_of_loyalty && !slots.has_bonds_slot {
        return Err("RecruitUnit: Bonds of Loyalty slot is not available".into());
    }
    if !use_bonds_of_loyalty && !slots.has_normal_slot {
        return Err("RecruitUnit: no normal command slot available".into());
    }

    if state.offers.units.get(offer_index) != Some(unit_id) {
        return Err(format!(
            "RecruitUnit: unit '{}' not found in unit offer at index {}",
            unit_id.as_str(),
            offer_index
        ));
    }

    let unit_def = get_unit(unit_id.as_str())
        .ok_or_else(|| format!("RecruitUnit: unknown unit '{}'", unit_id.as_str()))?;

    let effective_city_color = if has_white_city_access(state, ctx.coord) {
        Some(BasicManaColor::White)
    } else {
        ctx.site.and_then(|s| s.city_color)
    };
    if !unit_available_at_camp_or_site(
        unit_def,
        recruit_site,
        effective_city_color,
        state
            .scenario_config
            .cross_recruit_keep_village_and_tower_monastery,
        ctx.camp_adjacent,
    ) {
        return Err(format!(
            "RecruitUnit: unit '{}' is not available at {:?}",
            unit_id.as_str(),
            recruit_site
        ));
    }

    if violates_hero_thug_exclusion(unit_id.as_str(), &player.units_recruited_this_interaction) {
        return Err(format!(
            "RecruitUnit: unit '{}' violates hero/thug exclusion",
            unit_id.as_str()
        ));
    }

    let options = compute_camp_or_site_recruit_cost_options(
        state,
        player_idx,
        ctx.site,
        recruit_site,
        unit_def,
        ctx.effective_influence,
        use_bonds_of_loyalty,
    );
    let selected = options
        .into_iter()
        .find(|opt| {
            opt.influence_cost == expected_cost
                && opt.reputation_penalty == discount_reputation_penalty
        })
        .ok_or_else(|| {
            format!(
                "RecruitUnit: cost/penalty mismatch for '{}' (expected cost {} rep {})",
                unit_id.as_str(),
                expected_cost,
                discount_reputation_penalty
            )
        })?;

    if ctx.effective_influence < selected.influence_cost {
        return Err("RecruitUnit: insufficient influence".into());
    }

    let mana_token_color = if unit_def.requires_mana_to_recruit() {
        let color = mana_color.ok_or_else(|| {
            format!(
                "RecruitUnit: '{}' requires paying 1 basic mana",
                unit_id.as_str()
            )
        })?;
        if !crate::mana::can_afford_for_current_mode(
            state,
            player_idx,
            mk_types::enums::ManaColor::from(color),
        ) {
            return Err(format!(
                "RecruitUnit: cannot afford {:?} mana for '{}'",
                color,
                unit_id.as_str()
            ));
        }
        Some(color)
    } else {
        if mana_color.is_some() {
            return Err(format!(
                "RecruitUnit: '{}' does not accept a mana payment",
                unit_id.as_str()
            ));
        }
        if state.players[player_idx].has_immediate_spend_mana() {
            return Err(format!(
                "RecruitUnit: '{}' cannot consume active immediate-spend mana",
                unit_id.as_str()
            ));
        }
        None
    };

    Ok(RecruitUnitPlan {
        offer_index,
        influence_cost: selected.influence_cost,
        level: unit_def.level,
        use_bonds_of_loyalty,
        consumed_recruit_discount: selected.consumed_recruit_discount,
        mana_token_color,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use arrayvec::ArrayVec;
    use mk_data::scenarios::{full_conquest_4p_teams, SCENARIO_FULL_CONQUEST_4P_TEAMS};
    use mk_data::units::{get_unit, UNIT_UTEM_GUARDSMEN};
    use mk_types::enums::{Hero, RoundPhase, SiteType, Team, Terrain, TileId};
    use mk_types::hex::HexCoord;
    use mk_types::ids::UnitId;
    use mk_types::state::{HexState, Site};

    #[test]
    fn validate_recruit_unit_rejects_sharing_non_exempt_hex() {
        let heroes = [Hero::Arythea, Hero::Tovak, Hero::Goldyx, Hero::Norowas];
        let mut state = crate::setup::try_create_multiplayer_game_with_teams(
            42,
            &heroes,
            Some(&[Team::TeamA, Team::TeamA, Team::TeamB, Team::TeamB]),
            full_conquest_4p_teams(),
            SCENARIO_FULL_CONQUEST_4P_TEAMS,
        )
        .expect("valid 2v2 game");
        state.round_phase = RoundPhase::PlayerTurns;
        state.current_player_index = 0;

        let keep_hex = HexCoord::new(1, 0);
        let p1_id = state.players[1].id.clone();
        state.map.hexes.insert(
            keep_hex.key(),
            HexState {
                coord: keep_hex,
                terrain: Terrain::Plains,
                tile_id: TileId::StartingB,
                site: Some(Site {
                    site_type: SiteType::Keep,
                    owner: Some(p1_id.clone()),
                    is_conquered: true,
                    is_burned: false,
                    is_secret: false,
                    city_color: None,
                    mine_color: None,
                    deep_mine_colors: None,
                }),
                rampaging_enemies: ArrayVec::new(),
                enemies: ArrayVec::new(),
                ruins_token: None,
                shield_tokens: vec![p1_id],
            },
        );
        state.players[0].position = Some(keep_hex);
        state.players[1].position = Some(HexCoord::new(2, 0));
        state.players[2].position = Some(HexCoord::new(-2, 0));
        state.players[3].position = Some(HexCoord::new(-3, 0));
        state.players[0].influence_points = 10;
        state.offers.units = vec![UnitId::from(UNIT_UTEM_GUARDSMEN)];
        let unit_def = get_unit(UNIT_UTEM_GUARDSMEN).expect("Utem Guardsmen exists");
        let cost = compute_unit_recruit_cost(
            &state,
            0,
            state.map.hexes.get(&keep_hex.key()).unwrap().site.as_ref().unwrap(),
            RecruitSite::Keep,
            unit_def,
            state.players[0].influence_points,
            false,
        );

        let unit_id = UnitId::from(UNIT_UTEM_GUARDSMEN);
        let req = RecruitUnitRequest {
            unit_id: &unit_id,
            offer_index: 0,
            influence_cost: cost,
            use_bonds_of_loyalty: false,
            discount_reputation_penalty: 0,
            mana_color: None,
        };
        assert!(validate_recruit_unit(&state, 0, req).is_ok());

        // Teammate enters the same Keep -> shared non-exempt hex guard rejects recruitment.
        state.players[1].position = Some(keep_hex);
        let err = validate_recruit_unit(&state, 0, req)
            .expect_err("recruitment must fail on shared non-exempt hex");
        assert!(
            err.contains("sharing a non-exempt hex"),
            "unexpected error: {err}"
        );
    }
}
