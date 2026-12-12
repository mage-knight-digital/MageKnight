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
use mk_types::ids::{EnemyTokenId, PlayerId};
use mk_types::pending::SiteReward;
use mk_types::state::*;


use super::sites;
use crate::skills::skills_complex;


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

/// Number of turn ends (counting the current conquering turn) before the game
/// ends once all cities are conquered.
///
/// Rulebook ("Full Conquest" / "Solo Conquest"): when all cities are conquered,
/// every player — including the player who conquered the last city — takes one
/// last turn (the Dummy player does not, and is skipped during final turns in
/// `end_turn::advance_turn`). Counting the conquering turn itself plus one final
/// turn per human player gives `players.len() + 1`.
fn final_turns_after_all_cities_conquered(state: &GameState) -> u32 {
    state.players.len() as u32 + 1
}

struct CombatEndSummary {
    site_conquered: bool,
    all_non_summoned_defeated: bool,
    city_shield_owners: Vec<PlayerId>,
    combat_hex_coord: Option<HexCoord>,
    combat_context: CombatContext,
    fame_gained: u32,
    defeated_garrison_fame: u32,
    has_any_required: bool,
    is_at_fortified_site: bool,
    assault_origin: Option<HexCoord>,
    defeated_map_tokens_by_hex: Vec<(HexCoord, Vec<EnemyTokenId>)>,
    failure_discard_tokens_by_hex: Vec<(HexCoord, Vec<EnemyTokenId>)>,
    summoned_tokens_to_discard: Vec<(EnemyTokenId, EnemyColor)>,
    participant_player_ids: Vec<PlayerId>,
}

#[derive(Default)]
struct CombatEndOutcomes {
    conquered_site_type: Option<SiteType>,
    burn_monastery_reward: bool,
    ruins_reward: Option<SiteReward>,
    withdraw_to: Option<HexCoord>,
}

/// Outcome reported by `CombatEnded`, taken from the combat as it finishes.
fn completed_combat(combat: &CombatState) -> CompletedCombat {
    CompletedCombat {
        victory: combat.enemies.iter().all(|e| e.is_defeated),
        enemies_defeated: combat.enemies.iter().filter(|e| e.is_defeated).count() as u32,
        fame_gained: combat.fame_gained,
    }
}

fn summarize_combat_end(combat: &CombatState) -> CombatEndSummary {
    let has_any_required = combat.enemies.iter().any(|e| e.is_required_for_conquest);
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
    let site_conquered = (has_any_required && all_required_defeated)
        || (!has_any_required && all_non_summoned_defeated);

    let city_shield_owners = crate::combat::collect_city_shield_owners(combat);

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
            CombatEnemyOrigin::EncounterOnly { .. } | CombatEnemyOrigin::SummonedReturned => {}
        }
    }

    let defeated_garrison_fame: u32 = combat
        .enemies
        .iter()
        .filter(|e| e.is_required_for_conquest && e.is_defeated && !e.is_summoned())
        .filter_map(|e| mk_data::enemies::get_enemy(e.enemy_id.as_str()))
        .map(|def| def.fame)
        .sum();

    let participant_player_ids = combat
        .enemy_assignments
        .as_ref()
        .map(|assignments| {
            assignments
                .keys()
                .map(|id| PlayerId::from(id.as_str()))
                .collect()
        })
        .unwrap_or_default();

    CombatEndSummary {
        site_conquered,
        all_non_summoned_defeated,
        city_shield_owners,
        combat_hex_coord: combat.combat_hex_coord,
        combat_context: combat.combat_context,
        fame_gained: combat.fame_gained,
        defeated_garrison_fame,
        has_any_required,
        is_at_fortified_site: combat.is_at_fortified_site,
        assault_origin: combat.assault_origin,
        defeated_map_tokens_by_hex,
        failure_discard_tokens_by_hex,
        summoned_tokens_to_discard,
        participant_player_ids,
    }
}

/// Remove defeated and failed temporary map tokens, handle Spawning Grounds replacement
/// and rampaging reputation bonuses, and discard summoned tokens.
fn reconcile_combat_tokens(
    state: &mut GameState,
    player_idx: usize,
    summary: &CombatEndSummary,
) {
    // 1. Remove defeated map-linked tokens from their exact source hexes, discard them,
    //    handle Spawning Grounds partial-defeat replacements, and update rampaging slots.
    for (hex_coord, defeated_tokens) in &summary.defeated_map_tokens_by_hex {
        let hex_key = hex_coord.key();
        if let Some(hex) = state.map.hexes.get_mut(&hex_key) {
            let to_remove =
                remove_and_discard_hex_tokens(hex, &mut state.enemy_tokens, defeated_tokens);

            // Spawning Grounds failed combat: undefeated enemies remain on the site and
            // each defeated enemy is replaced by a newly drawn enemy token (face up).
            if !summary.site_conquered && !to_remove.is_empty() {
                if let Some(replacement_color) = hex
                    .site
                    .as_ref()
                    .filter(|s| !s.is_conquered && replaces_defeated_enemies_on_failure(s.site_type))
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
                let remaining_colors: Vec<EnemyColor> = hex.enemies.iter().map(|e| e.color).collect();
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
}

fn check_city_conquered_scenario_end(state: &mut GameState) {
    if state.scenario_end_triggered
        || state.scenario_config.end_trigger != ScenarioEndTrigger::CityConquered
    {
        return;
    }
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

pub(crate) fn check_mines_liberation_scenario_end(state: &mut GameState) {
    if state.scenario_end_triggered
        || state.scenario_config.end_trigger != ScenarioEndTrigger::TilesRevealedAndMinesLiberated
    {
        return;
    }
    if !state.map.tile_deck.countryside.is_empty() || !state.map.tile_deck.core.is_empty() {
        return;
    }
    let all_mines_conquered = state
        .map
        .hexes
        .values()
        .filter_map(|h| h.site.as_ref())
        .filter(|s| s.site_type == SiteType::Mine)
        .all(|s| s.is_conquered);
    if all_mines_conquered {
        state.scenario_end_triggered = true;
        state.final_turns_remaining = Some(final_turns_after_all_cities_conquered(state));
    }
}

/// Apply context-specific site conquest ownership, shield tokens, and special rewards.
fn resolve_site_conquest(
    state: &mut GameState,
    player_idx: usize,
    summary: &CombatEndSummary,
) -> CombatEndOutcomes {
    let mut outcomes = CombatEndOutcomes::default();
    let player_id = state.players[player_idx].id.clone();

    match summary.combat_context {
        CombatContext::BurnMonastery => {
            if summary.all_non_summoned_defeated {
                if let Some(hex_coord) = summary.combat_hex_coord {
                    if let Some(hex) = state.map.hexes.get_mut(&hex_coord.key()) {
                        if let Some(ref mut site) = hex.site {
                            site.is_burned = true;
                            site.is_conquered = true;
                            site.owner = Some(player_id.clone());
                        }
                        hex.shield_tokens.push(player_id);
                    }
                }
                outcomes.burn_monastery_reward = true;
            }
        }
        CombatContext::AncientRuins => {
            if summary.all_non_summoned_defeated {
                if let Some(hex_coord) = summary.combat_hex_coord {
                    if let Some(hex) = state.map.hexes.get_mut(&hex_coord.key()) {
                        if let Some(ruins_token) = hex.ruins_token.take() {
                            if let Some(mk_data::ruins_tokens::RuinsTokenDef::Enemy(enemy_token)) =
                                mk_data::ruins_tokens::get_ruins_token(
                                    ruins_token.token_id.as_str(),
                                )
                            {
                                outcomes.ruins_reward = Some(
                                    mk_data::ruins_tokens::get_enemy_token_reward(enemy_token),
                                );
                            }
                            state.ruins_tokens.discard.push(ruins_token.token_id.clone());
                        }
                        if let Some(ref mut site) = hex.site {
                            if !site.is_conquered {
                                site.is_conquered = true;
                                site.owner = Some(player_id.clone());
                                hex.shield_tokens.push(player_id);
                            }
                        }
                    }
                }
            }
        }
        CombatContext::OtherPlayerKeep => {
            let keep_conquered = if summary.has_any_required {
                summary.site_conquered
            } else {
                summary.all_non_summoned_defeated
            };
            if keep_conquered {
                if let Some(hex_coord) = summary.combat_hex_coord {
                    if let Some(hex) = state.map.hexes.get_mut(&hex_coord.key()) {
                        if let Some(ref mut site) = hex.site {
                            site.owner = Some(player_id.clone());
                        }
                        hex.shield_tokens.clear();
                        hex.shield_tokens.push(player_id);
                    }
                }
                // Half fame (rounded up) for the Keep garrison only: fame was added
                // incrementally during attacks, so subtract the excess for defeated garrison
                // enemies while leaving any provoked rampaging enemy fame intact.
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
            } else if summary.is_at_fortified_site {
                outcomes.withdraw_to = summary.assault_origin;
            }
        }
        CombatContext::Standard | CombatContext::CooperativeAssault => {
            if let Some(hex_coord) = summary.combat_hex_coord {
                if let Some(hex) = state.map.hexes.get_mut(&hex_coord.key()) {
                    let is_city = hex
                        .site
                        .as_ref()
                        .map(|s| s.site_type == SiteType::City)
                        .unwrap_or(false);
                    if is_city {
                        let was_already_conquered = hex
                            .site
                            .as_ref()
                            .map(|s| s.is_conquered)
                            .unwrap_or(false);
                        if !was_already_conquered {
                            // Rulebook p.8 (Combat Outcomes): place 1 shield per defeated
                            // city defender in chronological order, even on partial/failed
                            // assaults so earlier waves retain credit and tie-break order.
                            for shield_owner in &summary.city_shield_owners {
                                hex.shield_tokens.push(shield_owner.clone());
                            }
                            if summary.site_conquered {
                                let leader =
                                    crate::end_turn::resolve_city_leader(&hex.shield_tokens)
                                        .cloned();
                                if let Some(ref mut site) = hex.site {
                                    site.is_conquered = true;
                                    site.owner = leader;
                                    outcomes.conquered_site_type = Some(site.site_type);
                                }
                            }
                        }
                    } else if summary.site_conquered {
                        let mut conquered_mine_rep: i32 = 0;
                        let tile_id = hex.tile_id;
                        if let Some(ref mut site) = hex.site {
                            if !site.is_conquered {
                                site.is_conquered = true;
                                site.owner = Some(player_id.clone());
                                outcomes.conquered_site_type = Some(site.site_type);
                                hex.shield_tokens.push(player_id.clone());
                                if site.site_type == SiteType::Mine
                                    && state.scenario_config.mines_require_liberation
                                {
                                    conquered_mine_rep = if mk_data::tiles::is_core_tile(tile_id) {
                                        2
                                    } else {
                                        1
                                    };
                                }
                            }
                        }
                        if conquered_mine_rep > 0 {
                            state.players[player_idx].reputation =
                                (state.players[player_idx].reputation as i32 + conquered_mine_rep)
                                    .clamp(-7, 7) as i8;
                        }
                    }
                }
            }
            if outcomes.conquered_site_type == Some(SiteType::City) {
                check_city_conquered_scenario_end(state);
            }
            if !summary.site_conquered && summary.is_at_fortified_site {
                outcomes.withdraw_to = summary.assault_origin;
            }
        }
    }

    outcomes
}

/// End combat: remove defeated enemies from map hex, discard tokens, clean up state.
pub(super) fn end_combat(state: &mut GameState, player_idx: usize) {
    state.completed_combat = state.combat.as_deref().map(completed_combat);
    let summary = state.combat.as_deref().map(summarize_combat_end);

    let (outcomes, combat_context, participant_player_ids) = if let Some(ref summary) = summary {
        reconcile_combat_tokens(state, player_idx, summary);
        let outcomes = resolve_site_conquest(state, player_idx, summary);
        check_mines_liberation_scenario_end(state);
        (
            outcomes,
            Some(summary.combat_context),
            summary.participant_player_ids.clone(),
        )
    } else {
        (CombatEndOutcomes::default(), None, Vec::new())
    };

    if outcomes.burn_monastery_reward {
        sites::queue_site_reward(state, player_idx, SiteReward::Artifact { count: 1 });
    }
    if let Some(reward) = outcomes.ruins_reward {
        sites::queue_site_reward(state, player_idx, reward);
    }
    if let Some(site_type) = outcomes.conquered_site_type {
        if let Some(reward) = conquest_reward(site_type) {
            sites::queue_site_reward(state, player_idx, reward);
        }
    }

    // Dueling: award fame bonus if target defeated without unit involvement
    skills_complex::resolve_dueling_fame_bonus(state, player_idx);

    // Expire combat-duration modifiers
    crate::modifiers::expire_modifiers_combat(&mut state.active_modifiers);

    // Clear combat state
    state.combat = None;

    for (idx, player) in state.players.iter_mut().enumerate() {
        let is_active_player = idx == player_idx;
        let is_participant = is_active_player || participant_player_ids.contains(&player.id);
        if is_participant {
            player.combat_accumulator = Default::default();
            for unit in &mut player.units {
                unit.used_resistance_this_combat = false;
            }
            player.skill_cooldowns.used_this_combat.clear();
        }
        if is_active_player {
            player.flags.insert(PlayerFlags::HAS_TAKEN_ACTION_THIS_TURN);
            player.flags.insert(PlayerFlags::HAS_COMBATTED_THIS_TURN);
            if let Some(origin) = outcomes.withdraw_to {
                player.position = Some(origin);
            }
        }
    }

    if combat_context == Some(CombatContext::CooperativeAssault) {
        crate::cooperative_assault::begin_post_assault_end_turn(
            state,
            player_idx,
            &participant_player_ids,
        );
    }
}

