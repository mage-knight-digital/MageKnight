//! End-of-combat processing and modifier expiration.

use mk_data::enemy_piles::{
    discard_enemy_token, draw_enemy_token, enemy_id_from_token, rampaging_enemy_color,
    rampaging_reputation_bonus,
};
use mk_data::sites::{
    adventure_site_enemies, conquest_reward, replaces_defeated_enemies_on_failure,
};
use mk_types::enums::*;
use mk_types::hex::HexCoord;
use mk_types::ids::EnemyTokenId;
use mk_types::pending::SiteReward;
use mk_types::state::*;


use super::sites;
use super::skills_complex;


/// Insert `token_id` into the bucket for `hex_coord`, preserving first-seen hex order.
fn push_to_hex_bucket(
    buckets: &mut Vec<(HexCoord, Vec<EnemyTokenId>)>,
    hex_coord: HexCoord,
    token_id: EnemyTokenId,
) {
    if let Some((_, tokens)) = buckets.iter_mut().find(|(coord, _)| *coord == hex_coord) {
        tokens.push(token_id);
    } else {
        buckets.push((hex_coord, vec![token_id]));
    }
}

/// Remove `tokens_to_remove` from `hex.enemies` one-for-one by exact `EnemyTokenId`
/// and discard each removed token to its color discard pile.
fn remove_and_discard_hex_tokens(
    hex: &mut HexState,
    enemy_tokens: &mut EnemyTokenPiles,
    tokens_to_remove: &[EnemyTokenId],
) -> Vec<(EnemyTokenId, EnemyColor)> {
    let mut removed_tokens = Vec::new();
    for token_id in tokens_to_remove {
        if let Some(pos) = hex.enemies.iter().position(|he| he.token_id == *token_id) {
            let removed = hex.enemies.remove(pos);
            discard_enemy_token(enemy_tokens, &removed.token_id, removed.color);
            removed_tokens.push((removed.token_id, removed.color));
        }
    }
    removed_tokens
}

/// Number of turn ends (counting the current turn) before the game ends once
/// all cities are conquered.
///
/// Solo (Dummy player present): "When all cities are conquered, you have one last
/// turn (the Dummy player does not)" — the current turn plus one more player turn.
/// Dummy turns are skipped during final turns (see `end_turn::advance_turn`).
/// Multiplayer: one countdown step per player, starting with the current turn.
fn final_turns_after_all_cities_conquered(state: &GameState) -> u32 {
    let player_count = state.players.len() as u32;
    if state.players.len() == 1 && state.dummy_player.is_some() {
        player_count + 1
    } else {
        player_count
    }
}

/// End combat: remove defeated enemies from map hex, discard tokens, clean up state.
pub(super) fn end_combat(state: &mut GameState, player_idx: usize) {
    struct CombatEndSummary {
        site_conquered: bool,
        has_any_required: bool,
        all_non_summoned_defeated: bool,
        defeated_count_for_city: usize,
        combat_hex_coord: Option<HexCoord>,
        combat_context: CombatContext,
        fame_gained: u32,
        defeated_garrison_fame: u32,
        is_at_fortified_site: bool,
        assault_origin: Option<HexCoord>,
        defeated_map_tokens_by_hex: Vec<(HexCoord, Vec<EnemyTokenId>)>,
        failure_discard_tokens_by_hex: Vec<(HexCoord, Vec<EnemyTokenId>)>,
        summoned_tokens_to_discard: Vec<(EnemyTokenId, EnemyColor)>,
    }

    let summary = state.combat.as_ref().map(|combat| {
        let has_any_required = combat
            .enemies
            .iter()
            .any(|e| e.is_required_for_conquest);
        let all_required_defeated = combat
            .enemies
            .iter()
            .filter(|e| e.is_required_for_conquest)
            .all(|e| e.is_defeated);
        let non_summoned_count = combat.enemies.iter().filter(|e| !e.is_summoned()).count();
        let all_non_summoned_defeated = non_summoned_count > 0
            && combat
                .enemies
                .iter()
                .filter(|e| !e.is_summoned())
                .all(|e| e.is_defeated);
        let is_burn = combat.combat_context == CombatContext::BurnMonastery;
        let site_conquered = !is_burn
            && ((has_any_required && all_required_defeated)
                || (!has_any_required && all_non_summoned_defeated));

        let defeated_count_for_city = if has_any_required {
            combat
                .enemies
                .iter()
                .filter(|e| e.is_required_for_conquest && e.is_defeated)
                .count()
        } else {
            combat
                .enemies
                .iter()
                .filter(|e| !e.is_summoned() && e.is_defeated)
                .count()
        };

        let mut defeated_map_tokens_by_hex: Vec<(HexCoord, Vec<EnemyTokenId>)> = Vec::new();
        let mut failure_discard_tokens_by_hex: Vec<(HexCoord, Vec<EnemyTokenId>)> = Vec::new();
        let mut summoned_tokens_to_discard: Vec<(EnemyTokenId, EnemyColor)> = Vec::new();

        for enemy in &combat.enemies {
            match &enemy.origin {
                CombatEnemyOrigin::MapToken {
                    hex_coord,
                    token_id,
                } => {
                    if enemy.is_defeated {
                        push_to_hex_bucket(
                            &mut defeated_map_tokens_by_hex,
                            *hex_coord,
                            token_id.clone(),
                        );
                    } else if combat.discard_enemies_on_failure
                        && Some(*hex_coord) == combat.combat_hex_coord
                    {
                        push_to_hex_bucket(
                            &mut failure_discard_tokens_by_hex,
                            *hex_coord,
                            token_id.clone(),
                        );
                    }
                }
                CombatEnemyOrigin::Summoned { token_id, color } => {
                    summoned_tokens_to_discard.push((token_id.clone(), *color));
                }
                CombatEnemyOrigin::EncounterOnly | CombatEnemyOrigin::SummonedReturned => {}
            }
        }

        let defeated_garrison_fame: u32 = combat
            .enemies
            .iter()
            .filter(|e| e.is_required_for_conquest && e.is_defeated && !e.is_summoned())
            .filter_map(|e| mk_data::enemies::get_enemy(e.enemy_id.as_str()))
            .map(|def| def.fame)
            .sum();

        CombatEndSummary {
            site_conquered,
            has_any_required,
            all_non_summoned_defeated,
            defeated_count_for_city,
            combat_hex_coord: combat.combat_hex_coord,
            combat_context: combat.combat_context,
            fame_gained: combat.fame_gained,
            defeated_garrison_fame,
            is_at_fortified_site: combat.is_at_fortified_site,
            assault_origin: combat.assault_origin,
            defeated_map_tokens_by_hex,
            failure_discard_tokens_by_hex,
            summoned_tokens_to_discard,
        }
    });

    let mut conquered_site_type: Option<SiteType> = None;
    let mut burn_monastery_reward = false;
    let mut ruins_reward: Option<SiteReward> = None;
    let mut withdraw_to: Option<HexCoord> = None;

    if let Some(summary) = summary {
        // 1. Remove defeated map-linked tokens from their exact source hexes, discard them,
        //    handle Spawning Grounds partial-defeat replacements, and update rampaging slots.
        for (hex_coord, defeated_tokens) in &summary.defeated_map_tokens_by_hex {
            let hex_key = hex_coord.key();
            if let Some(hex) = state.map.hexes.get_mut(&hex_key) {
                let to_remove = remove_and_discard_hex_tokens(
                    hex,
                    &mut state.enemy_tokens,
                    defeated_tokens,
                );

                // Spawning Grounds failed combat: undefeated enemies remain on the site and
                // each defeated enemy is replaced by a newly drawn enemy token (face up).
                if !summary.site_conquered && !to_remove.is_empty() {
                    if let Some(replacement_color) = hex
                        .site
                        .as_ref()
                        .filter(|s| {
                            !s.is_conquered && replaces_defeated_enemies_on_failure(s.site_type)
                        })
                        .and_then(|s| adventure_site_enemies(s.site_type))
                        .map(|cfg| cfg.color)
                    {
                        for _ in 0..to_remove.len() {
                            if hex.enemies.is_full() {
                                break;
                            }
                            if let Some(token) = draw_enemy_token(
                                &mut state.enemy_tokens,
                                replacement_color,
                                &mut state.rng,
                            ) {
                                let enemy_id_str = enemy_id_from_token(&token);
                                let color = mk_data::enemies::get_enemy(&enemy_id_str)
                                    .map(|def| def.color)
                                    .unwrap_or(replacement_color);
                                hex.enemies.push(HexEnemy {
                                    token_id: token,
                                    color,
                                    is_revealed: true,
                                });
                            }
                        }
                    }
                }

                // Clear rampaging enemy type slots whose tokens have all been defeated,
                // and accumulate reputation bonus for each cleared rampaging encounter.
                // Draconum: +2 rep, Marauding Orcs: +1 rep per token defeated.
                if !to_remove.is_empty() {
                    let mut rampaging_rep_delta: i32 = 0;
                    let remaining_colors: Vec<EnemyColor> =
                        hex.enemies.iter().map(|e| e.color).collect();
                    hex.rampaging_enemies.retain(|rampaging_type| {
                        let color = rampaging_enemy_color(*rampaging_type);
                        if remaining_colors.contains(&color) {
                            true // matching-color enemies still on hex, keep slot
                        } else {
                            rampaging_rep_delta += rampaging_reputation_bonus(*rampaging_type);
                            false // all enemies of this color defeated, clear slot
                        }
                    });
                    if rampaging_rep_delta > 0 {
                        state.players[player_idx].reputation =
                            (state.players[player_idx].reputation as i32 + rampaging_rep_delta)
                                .clamp(-7, 7) as i8;
                    }
                }
            }
        }

        // 2. If discard_enemies_on_failure is set, remove and discard any undefeated
        //    map-linked enemies from the primary combat hex (e.g., Dungeon/Tomb/BurnMonastery/
        //    OtherPlayerKeep temporary garrison), without touching other hexes or triggering
        //    Spawning Grounds replacement or rampaging reputation bonuses.
        for (hex_coord, discard_tokens) in &summary.failure_discard_tokens_by_hex {
            if let Some(hex) = state.map.hexes.get_mut(&hex_coord.key()) {
                remove_and_discard_hex_tokens(hex, &mut state.enemy_tokens, discard_tokens);
            }
        }

        // 3. Discard any summoned enemy tokens still in combat (defeated or remaining)
        //    without touching map hexes.
        for (token_id, color) in &summary.summoned_tokens_to_discard {
            discard_enemy_token(&mut state.enemy_tokens, token_id, *color);
        }

        // 4. Conquest marking: if all required-for-conquest enemies defeated (or all
        //    non-summoned enemies when no required markers) and hex has an unconquered site.
        //    BurnMonastery has its own conquest + shield logic below.
        if summary.site_conquered {
            if let Some(hex_coord) = summary.combat_hex_coord {
                if let Some(hex) = state.map.hexes.get_mut(&hex_coord.key()) {
                    let is_city = hex
                        .site
                        .as_ref()
                        .map(|s| s.site_type == SiteType::City)
                        .unwrap_or(false);
                    if let Some(ref mut site) = hex.site {
                        if !site.is_conquered {
                            site.is_conquered = true;
                            site.owner = Some(state.players[player_idx].id.clone());
                            conquered_site_type = Some(site.site_type);
                        }
                    }
                    // Place shield tokens: cities get 1 per defeated enemy, other sites get 1
                    let token_count = if is_city {
                        summary.defeated_count_for_city
                    } else {
                        1
                    };
                    for _ in 0..token_count {
                        hex.shield_tokens
                            .push(state.players[player_idx].id.clone());
                    }
                }
            }
        }

        // CityConquered scenario end: triggered when ALL cities are now conquered
        if !state.scenario_end_triggered
            && state.scenario_config.end_trigger == ScenarioEndTrigger::CityConquered
            && conquered_site_type == Some(SiteType::City)
        {
            let conquered_city_count = state
                .map
                .hexes
                .values()
                .filter(|h| {
                    h.site
                        .as_ref()
                        .map(|s| s.site_type == SiteType::City && s.is_conquered)
                        .unwrap_or(false)
                })
                .count() as u32;
            if conquered_city_count >= state.scenario_config.city_tile_count {
                state.scenario_end_triggered = true;
                state.final_turns_remaining = Some(final_turns_after_all_cities_conquered(state));
            }
        }

        // BurnMonastery victory: if combat_context == BurnMonastery and all non-summoned enemies defeated
        if summary.combat_context == CombatContext::BurnMonastery
            && summary.all_non_summoned_defeated
        {
            if let Some(hex_coord) = summary.combat_hex_coord {
                if let Some(hex) = state.map.hexes.get_mut(&hex_coord.key()) {
                    if let Some(ref mut site) = hex.site {
                        site.is_burned = true;
                        site.is_conquered = true;
                        site.owner = Some(state.players[player_idx].id.clone());
                    }
                    // Place shield token
                    hex.shield_tokens
                        .push(state.players[player_idx].id.clone());
                }
            }
        }

        // AncientRuins victory: collect data for reward queueing
        if summary.combat_context == CombatContext::AncientRuins
            && summary.all_non_summoned_defeated
        {
            if let Some(hex_coord) = summary.combat_hex_coord {
                if let Some(hex) = state.map.hexes.get_mut(&hex_coord.key()) {
                    // Remove ruins token from hex and discard to pile
                    if let Some(ruins_token) = hex.ruins_token.take() {
                        // Look up the enemy token's reward
                        if let Some(mk_data::ruins_tokens::RuinsTokenDef::Enemy(enemy_token)) =
                            mk_data::ruins_tokens::get_ruins_token(ruins_token.token_id.as_str())
                        {
                            ruins_reward =
                                Some(mk_data::ruins_tokens::get_enemy_token_reward(enemy_token));
                        }
                        state.ruins_tokens.discard.push(ruins_token.token_id.clone());
                    }

                    // Conquest marking (ruins site conquered)
                    if let Some(ref mut site) = hex.site {
                        if !site.is_conquered {
                            site.is_conquered = true;
                            site.owner = Some(state.players[player_idx].id.clone());
                        }
                    }
                    // Place shield token
                    hex.shield_tokens
                        .push(state.players[player_idx].id.clone());
                }
            }
        }

        // OtherPlayerKeep victory: replace shield token, transfer ownership, halve fame
        let other_keep_conquered = if summary.has_any_required {
            summary.site_conquered
        } else {
            summary.all_non_summoned_defeated
        };
        if summary.combat_context == CombatContext::OtherPlayerKeep && other_keep_conquered {
            if let Some(hex_coord) = summary.combat_hex_coord {
                if let Some(hex) = state.map.hexes.get_mut(&hex_coord.key()) {
                    let attacker_id = state.players[player_idx].id.clone();
                    // Transfer ownership
                    if let Some(ref mut site) = hex.site {
                        site.owner = Some(attacker_id.clone());
                    }
                    // Replace shield tokens: remove all previous, add attacker's
                    hex.shield_tokens.clear();
                    hex.shield_tokens.push(attacker_id);
                }
            }
            // Half fame (rounded up) for the Keep garrison only: fame was added incrementally
            // during attacks, so subtract the excess for defeated garrison enemies while leaving
            // any provoked rampaging enemy fame intact.
            let garrison_fame = if summary.has_any_required {
                summary.defeated_garrison_fame.min(summary.fame_gained)
            } else {
                summary.fame_gained
            };
            let half_fame = garrison_fame.div_ceil(2);
            let reduction = garrison_fame - half_fame;
            if reduction > 0 {
                state.players[player_idx].fame =
                    state.players[player_idx].fame.saturating_sub(reduction);
            }
        }

        // Track BurnMonastery victory for reward queueing after borrow ends
        burn_monastery_reward = summary.combat_context == CombatContext::BurnMonastery
            && summary.all_non_summoned_defeated;

        // Failed fortified assault: withdraw player to assault origin.
        if summary.is_at_fortified_site && !summary.site_conquered {
            withdraw_to = summary.assault_origin;
        }
    }

    // Queue burn monastery reward
    if burn_monastery_reward {
        sites::queue_site_reward(state, player_idx, SiteReward::Artifact { count: 1 });
    }

    // Queue ruins reward
    if let Some(reward) = ruins_reward {
        sites::queue_site_reward(state, player_idx, reward);
    }

    // Queue conquest reward if a site was newly conquered
    if let Some(site_type) = conquered_site_type {
        if let Some(reward) = conquest_reward(site_type) {
            sites::queue_site_reward(state, player_idx, reward);
        }
    }

    // Dueling: award fame bonus if target defeated without unit involvement
    skills_complex::resolve_dueling_fame_bonus(state, player_idx);

    // Expire combat-duration modifiers
    expire_modifiers_combat(&mut state.active_modifiers);

    // Clear combat state
    state.combat = None;
    let player = &mut state.players[player_idx];
    player.combat_accumulator = Default::default();
    player.flags.insert(PlayerFlags::HAS_TAKEN_ACTION_THIS_TURN);
    player.flags.insert(PlayerFlags::HAS_COMBATTED_THIS_TURN);

    // Reset unit combat-specific state
    for unit in &mut player.units {
        unit.used_resistance_this_combat = false;
    }

    // Clear combat-scoped skill cooldowns
    player.skill_cooldowns.used_this_combat.clear();

    // Withdraw player to assault origin after failed fortified assault
    if let Some(origin) = withdraw_to {
        state.players[player_idx].position = Some(origin);
    }
}


// =============================================================================
// Modifier expiration
// =============================================================================

/// Expire all modifiers with `Combat` duration.
pub(super) fn expire_modifiers_combat(modifiers: &mut Vec<mk_types::modifier::ActiveModifier>) {
    modifiers.retain(|m| m.duration != mk_types::modifier::ModifierDuration::Combat);
}


/// Expire `Turn` duration modifiers created by the given player.
pub fn expire_modifiers_turn_end(modifiers: &mut Vec<mk_types::modifier::ActiveModifier>, player_id: &mk_types::ids::PlayerId) {
    modifiers.retain(|m| {
        !(m.duration == mk_types::modifier::ModifierDuration::Turn
            && m.created_by_player_id == *player_id)
    });
}


/// Expire `UntilNextTurn` modifiers created by the given player (at their turn start).
pub fn expire_modifiers_turn_start(modifiers: &mut Vec<mk_types::modifier::ActiveModifier>, player_id: &mk_types::ids::PlayerId) {
    modifiers.retain(|m| {
        !(m.duration == mk_types::modifier::ModifierDuration::UntilNextTurn
            && m.created_by_player_id == *player_id)
    });
}


/// Expire all modifiers with `Round` duration.
pub fn expire_modifiers_round_end(modifiers: &mut Vec<mk_types::modifier::ActiveModifier>) {
    modifiers.retain(|m| m.duration != mk_types::modifier::ModifierDuration::Round);
}

