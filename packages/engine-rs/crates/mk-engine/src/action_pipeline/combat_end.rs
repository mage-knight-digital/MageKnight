//! End-of-combat processing and modifier expiration.

use mk_data::enemy_piles::{
    discard_enemy_token, draw_enemy_token, enemy_id_from_token, rampaging_enemy_color,
    rampaging_reputation_bonus,
};
use mk_data::sites::{
    adventure_site_enemies, conquest_reward, replaces_defeated_enemies_on_failure,
};
use mk_types::enums::*;
use mk_types::ids::EnemyTokenId;
use mk_types::pending::SiteReward;
use mk_types::state::*;


use super::sites;
use super::skills_complex;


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
    if let Some(ref combat) = state.combat {
        let all_required_defeated = combat
            .enemies
            .iter()
            .filter(|e| e.is_required_for_conquest)
            .all(|e| e.is_defeated);
        let has_any_required = combat
            .enemies
            .iter()
            .any(|e| e.is_required_for_conquest);
        let all_defeated = combat.enemies.iter().all(|e| e.is_defeated);
        let is_burn = combat.combat_context == CombatContext::BurnMonastery;
        let site_conquered = !is_burn
            && ((has_any_required && all_required_defeated) || (!has_any_required && all_defeated));

        // Collect all hexes whose enemies participated in this combat (primary combat hex
        // plus any additional provoked rampaging hexes).
        let mut hexes_to_clean: Vec<mk_types::hex::HexCoord> = Vec::new();
        if let Some(hex_coord) = combat.combat_hex_coord {
            hexes_to_clean.push(hex_coord);
        }
        for &prov_coord in &combat.provoked_hex_coords {
            if !hexes_to_clean.contains(&prov_coord) {
                hexes_to_clean.push(prov_coord);
            }
        }

        if !hexes_to_clean.is_empty() {
            // Collect defeated non-summoned enemy IDs to match one-for-one against hex enemies
            let mut remaining_defeated_ids: Vec<String> = combat
                .enemies
                .iter()
                .filter(|e| e.is_defeated && e.summoned_by_instance_id.is_none())
                .map(|e| e.enemy_id.as_str().to_string())
                .collect();

            for hex_coord in hexes_to_clean {
                let hex_key = hex_coord.key();
                if let Some(hex) = state.map.hexes.get_mut(&hex_key) {
                    // Remove enemies whose base ID matches a defeated enemy (one-for-one so duplicate
                    // enemy types on the same hex do not remove undefeated copies)
                    // and discard their tokens to the appropriate color pile
                    let mut to_remove: Vec<(EnemyTokenId, EnemyColor)> = Vec::new();

                    hex.enemies.retain(|enemy| {
                        let base_id = enemy_id_from_token(&enemy.token_id);
                        if let Some(pos) =
                            remaining_defeated_ids.iter().position(|id| id == &base_id)
                        {
                            remaining_defeated_ids.swap_remove(pos);
                            to_remove.push((enemy.token_id.clone(), enemy.color));
                            false
                        } else {
                            true
                        }
                    });

                    // Discard tokens to color piles
                    for (token_id, color) in &to_remove {
                        discard_enemy_token(&mut state.enemy_tokens, token_id, *color);
                    }

                    // Spawning Grounds failed combat: undefeated enemies remain on the site and
                    // each defeated enemy is replaced by a newly drawn enemy token (face up).
                    if !site_conquered && !to_remove.is_empty() {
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

        // If discard_enemies_on_failure is set, remove and discard any non-defeated enemies
        // from the hex on combat failure (e.g., BurnMonastery draws a temporary enemy).
        if combat.discard_enemies_on_failure {
            let all_defeated = combat.enemies.iter().all(|e| e.is_defeated);
            if !all_defeated {
                if let Some(hex_coord) = combat.combat_hex_coord {
                    if let Some(hex) = state.map.hexes.get_mut(&hex_coord.key()) {
                        let remaining: Vec<(EnemyTokenId, EnemyColor)> = hex
                            .enemies
                            .iter()
                            .map(|e| (e.token_id.clone(), e.color))
                            .collect();
                        hex.enemies.clear();
                        for (token_id, color) in &remaining {
                            discard_enemy_token(&mut state.enemy_tokens, token_id, *color);
                        }
                    }
                }
            }
        }
    }

    // Conquest marking: if all required-for-conquest enemies defeated and hex has an unconquered site.
    // Rampaging enemies provoked during an assault have is_required_for_conquest=false,
    // so they don't need to be defeated for the site to be conquered.
    let mut conquered_site_type: Option<SiteType> = None;
    let mut burn_monastery_reward = false;
    let mut ruins_reward: Option<SiteReward> = None;
    if let Some(ref combat) = state.combat {
        let all_required_defeated = combat
            .enemies
            .iter()
            .filter(|e| e.is_required_for_conquest)
            .all(|e| e.is_defeated);
        let has_any_required = combat
            .enemies
            .iter()
            .any(|e| e.is_required_for_conquest);
        let all_defeated = combat.enemies.iter().all(|e| e.is_defeated);
        // Conquest if: (1) all required enemies defeated (when there are required enemies), OR
        // (2) all enemies defeated (fallback for non-assault combats with no required markers)
        // BurnMonastery has its own conquest + shield logic below, skip the general path.
        let is_burn = combat.combat_context == CombatContext::BurnMonastery;
        if !is_burn && ((has_any_required && all_required_defeated) || (!has_any_required && all_defeated)) {
            // Count defeated enemies for per-enemy shield placement at cities
            let defeated_count = combat.enemies.iter().filter(|e| e.is_defeated).count();
            if let Some(hex_coord) = combat.combat_hex_coord {
                if let Some(hex) = state.map.hexes.get_mut(&hex_coord.key()) {
                    let is_city = hex.site.as_ref().map(|s| s.site_type == SiteType::City).unwrap_or(false);
                    if let Some(ref mut site) = hex.site {
                        if !site.is_conquered {
                            site.is_conquered = true;
                            site.owner = Some(state.players[player_idx].id.clone());
                            conquered_site_type = Some(site.site_type);
                        }
                    }
                    // Place shield tokens: cities get 1 per defeated enemy, other sites get 1
                    let token_count = if is_city { defeated_count } else { 1 };
                    for _ in 0..token_count {
                        hex.shield_tokens.push(state.players[player_idx].id.clone());
                    }
                    // Clear remaining enemies from hex (all defeated)
                    hex.enemies.clear();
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

        // BurnMonastery victory: if combat_context == BurnMonastery and all enemies defeated
        if combat.combat_context == CombatContext::BurnMonastery && all_defeated {
            if let Some(hex_coord) = combat.combat_hex_coord {
                if let Some(hex) = state.map.hexes.get_mut(&hex_coord.key()) {
                    if let Some(ref mut site) = hex.site {
                        site.is_burned = true;
                        site.is_conquered = true;
                        site.owner = Some(state.players[player_idx].id.clone());
                    }
                    // Place shield token
                    hex.shield_tokens.push(state.players[player_idx].id.clone());
                }
            }
        }

        // AncientRuins victory: collect data for reward queueing
        if combat.combat_context == CombatContext::AncientRuins && all_defeated {
            if let Some(hex_coord) = combat.combat_hex_coord {
                if let Some(hex) = state.map.hexes.get_mut(&hex_coord.key()) {
                    // Remove ruins token from hex and discard to pile
                    if let Some(ruins_token) = hex.ruins_token.take() {
                        // Look up the enemy token's reward
                        if let Some(mk_data::ruins_tokens::RuinsTokenDef::Enemy(enemy_token)) =
                            mk_data::ruins_tokens::get_ruins_token(ruins_token.token_id.as_str())
                        {
                            ruins_reward = Some(mk_data::ruins_tokens::get_enemy_token_reward(enemy_token));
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
                    hex.shield_tokens.push(state.players[player_idx].id.clone());
                }
            }
        }

        // OtherPlayerKeep victory: replace shield token, transfer ownership, halve fame
        if combat.combat_context == CombatContext::OtherPlayerKeep && all_defeated {
            if let Some(hex_coord) = combat.combat_hex_coord {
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
            // Half fame (rounded up): fame was added incrementally during attacks,
            // subtract the excess so the player keeps only ceil(fame/2).
            let full_fame = combat.fame_gained;
            let half_fame = full_fame.div_ceil(2);
            let reduction = full_fame - half_fame;
            if reduction > 0 {
                state.players[player_idx].fame =
                    state.players[player_idx].fame.saturating_sub(reduction);
            }
        }

        // Track BurnMonastery victory for reward queueing after borrow ends
        burn_monastery_reward = combat.combat_context == CombatContext::BurnMonastery && all_defeated;
    }

    // Queue burn monastery reward (outside the combat borrow)
    if burn_monastery_reward {
        sites::queue_site_reward(state, player_idx, SiteReward::Artifact { count: 1 });
    }

    // Queue ruins reward (outside the combat borrow)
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

    // Failed fortified assault: withdraw player to assault origin.
    // Must extract data before clearing combat state.
    let withdraw_to = if let Some(ref combat) = state.combat {
        let is_fortified = combat.is_at_fortified_site;
        let assault_origin = combat.assault_origin;
        let all_required_defeated = combat
            .enemies
            .iter()
            .filter(|e| e.is_required_for_conquest)
            .all(|e| e.is_defeated);
        let has_any_required = combat.enemies.iter().any(|e| e.is_required_for_conquest);
        let all_defeated = combat.enemies.iter().all(|e| e.is_defeated);
        let site_conquered = (has_any_required && all_required_defeated)
            || (!has_any_required && all_defeated);

        if is_fortified && !site_conquered {
            assault_origin
        } else {
            None
        }
    } else {
        None
    };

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

