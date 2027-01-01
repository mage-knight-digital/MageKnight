//! End-of-combat processing and modifier expiration.

use std::collections::{BTreeMap, BTreeSet};

use mk_data::enemy_piles::{
    enemy_id_from_token, rampaging_enemy_color, rampaging_reputation_bonus,
};
use mk_data::pile_helpers::TokenPileStore;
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

/// Number of turn ends (counting the current triggering turn) before the game
/// ends once a scenario's final-round objective is met (e.g., all cities
/// conquered, or all tiles revealed and all mines liberated).
///
/// Rulebook ("Full Conquest" / "Solo Conquest" / "Mine Liberation"): once the
/// objective triggers, every player — including the triggering player — takes
/// one last turn (the Dummy player does not, and is skipped during final turns
/// in `end_turn::advance_turn`). Counting the triggering turn itself plus one
/// final turn per human player gives `players.len() + 1`.
pub(crate) fn final_turns_after_scenario_objective(state: &GameState) -> u32 {
    state.players.len() as u32 + 1
}

struct CombatEndSummary {
    site_conquered: bool,
    any_leader_survived: bool,
    all_non_summoned_defeated: bool,
    all_volkare_troops_defeated: bool,
    city_shield_owners: Vec<PlayerId>,
    combat_hex_coord: Option<HexCoord>,
    maze_path: Option<MazePath>,
    combat_context: CombatContext,
    fame_gained: u32,
    defeated_garrison_fame: u32,
    has_any_required: bool,
    is_at_fortified_site: bool,
    assault_origin: Option<HexCoord>,
    defeated_map_tokens_by_hex: Vec<(HexCoord, Vec<EnemyTokenId>)>,
    failure_discard_tokens_by_hex: Vec<(HexCoord, Vec<EnemyTokenId>)>,
    summoned_tokens_to_discard: Vec<(EnemyTokenId, EnemyColor)>,
    defeated_volkare_tokens: Vec<EnemyTokenId>,
    defeated_pursuers: Vec<(u64, EnemyTokenId, EnemyColor)>,
    surviving_pursuer_ids: Vec<u64>,
    incantation_tokens_to_discard: Vec<(EnemyTokenId, EnemyColor)>,
    incantation_crystal_rolls: u32,
    pursuit_tokens_to_discard: Vec<(EnemyTokenId, EnemyColor)>,
    pursuit_defeated_any: bool,
    participant_player_ids: Vec<PlayerId>,
}

#[derive(Default)]
struct CombatEndOutcomes {
    conquered_site_type: Option<SiteType>,
    burn_monastery_reward: bool,
    ruins_reward: Option<SiteReward>,
    maze_reward: Option<SiteReward>,
    withdraw_to: Option<HexCoord>,
}

/// Outcome reported by `CombatEnded`, taken from the combat as it finishes.
fn completed_combat(
    combat: &CombatState,
    player: &PlayerState,
    all_troops_in_combat_defeated: bool,
    fame_gained: u32,
    troops_defeated: Vec<(EnemyTokenId, EnemyColor)>,
    volkare_army_defeated: bool,
) -> CompletedCombat {
    let volkare = combat.is_volkare_combat();
    let wounds = player.wounds_received_this_turn;
    CompletedCombat {
        victory: if volkare {
            all_troops_in_combat_defeated
        } else {
            combat.enemies.iter().all(|e| e.is_defeated)
        },
        enemies_defeated: if combat.combat_context == CombatContext::GhostlyAttack {
            0
        } else {
            combat
                .enemies
                .iter()
                .filter(|e| e.is_defeated && !e.is_volkare())
                .count() as u32
        },
        fame_gained,
        wounds_taken: wounds.hand + wounds.discard,
        knocked_out: player.flags.contains(PlayerFlags::KNOCKED_OUT),
        volkare_outcome: volkare.then_some(VolkareCombatOutcome {
            troops_defeated,
            all_troops_in_combat_defeated,
            volkare_army_defeated,
        }),
    }
}

fn summarize_combat_end(combat: &CombatState, scenario_config: &ScenarioConfig) -> CombatEndSummary {
    let has_any_required = combat.enemies.iter().any(|e| e.is_required_for_conquest);
    let all_required_defeated = combat
        .enemies
        .iter()
        .filter(|e| e.is_required_for_conquest)
        .all(|e| e.is_defeated);
    let (non_summoned_count, all_non_summoned_defeated) = combat
        .enemies
        .iter()
        .filter(|e| !e.is_summoned() && !e.is_volkare())
        .fold((0usize, true), |(count, all_defeated), enemy| {
            (count + 1, all_defeated && enemy.is_defeated)
        });
    let all_non_summoned_defeated = non_summoned_count > 0 && all_non_summoned_defeated;
    let all_volkare_troops_defeated = combat.all_volkare_troops_defeated();
    let has_combat_hex_defender = combat.enemies.iter().any(|e| {
        !e.is_summoned()
            && !e.is_volkare()
            && match &e.origin {
                CombatEnemyOrigin::MapToken { hex_coord, .. } => {
                    Some(*hex_coord) == combat.combat_hex_coord
                }
                CombatEnemyOrigin::EncounterOnly { .. } => true,
                CombatEnemyOrigin::FactionLeader { hex_coord, .. } => {
                    matches!(
                        combat.combat_context,
                        CombatContext::LiberateLocation | CombatContext::Standard
                    ) && *hex_coord == combat.combat_hex_coord
                }
                CombatEnemyOrigin::Pursuer { .. }
                | CombatEnemyOrigin::Incantation { .. }
                | CombatEnemyOrigin::Summoned { .. }
                | CombatEnemyOrigin::SummonedReturned
                | CombatEnemyOrigin::VolkareTroop { .. }
                | CombatEnemyOrigin::VolkarePersonal { .. } => false,
            }
    });
    let site_conquered = if combat.is_volkare_combat()
        || matches!(
            combat.combat_context,
            CombatContext::Pursuit
                | CombatContext::Incantation
                | CombatContext::VolkarePursuit
                | CombatContext::GhostlyAttack
        )
        || !has_combat_hex_defender
    {
        false
    } else {
        (has_any_required && all_required_defeated)
            || (!has_any_required && all_non_summoned_defeated)
    };

    let city_shield_owners = crate::combat::collect_city_shield_owners(combat);

    let mut defeated_map_tokens_by_hex: Vec<(HexCoord, Vec<EnemyTokenId>)> = Vec::new();
    let mut failure_discard_tokens_by_hex: Vec<(HexCoord, Vec<EnemyTokenId>)> = Vec::new();
    let mut summoned_tokens_to_discard: Vec<(EnemyTokenId, EnemyColor)> = Vec::new();
    let mut defeated_volkare_tokens: Vec<EnemyTokenId> = Vec::new();
    let mut defeated_pursuers: Vec<(u64, EnemyTokenId, EnemyColor)> = Vec::new();
    let mut surviving_pursuer_ids: Vec<u64> = Vec::new();
    let mut incantation_tokens_to_discard: Vec<(EnemyTokenId, EnemyColor)> = Vec::new();
    let mut incantation_crystal_rolls: u32 = 0;
    let mut pursuit_tokens_to_discard: Vec<(EnemyTokenId, EnemyColor)> = Vec::new();
    let mut pursuit_defeated_any = false;

    for enemy in &combat.enemies {
        if combat.combat_context == CombatContext::VolkarePursuit
            && !enemy.is_summoned()
            && !enemy.is_volkare()
            && enemy.is_defeated
        {
            pursuit_defeated_any = true;
        }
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
            CombatEnemyOrigin::VolkareTroop { token_id } => {
                if enemy.is_defeated {
                    defeated_volkare_tokens.push(token_id.clone());
                }
            }
            CombatEnemyOrigin::Pursuer {
                pursuer_id,
                token_id,
                color,
            } => {
                if enemy.is_defeated {
                    defeated_pursuers.push((*pursuer_id, token_id.clone(), *color));
                } else {
                    surviving_pursuer_ids.push(*pursuer_id);
                }
            }
            CombatEnemyOrigin::Incantation { token_id, color } => {
                // Both defeated and undefeated Incantation enemies return to discard.
                incantation_tokens_to_discard.push((token_id.clone(), *color));
                incantation_crystal_rolls += match color {
                    EnemyColor::Brown => 1,
                    EnemyColor::Red => 2,
                    _ => 1,
                };
            }
            CombatEnemyOrigin::EncounterOnly { token_id } => {
                if matches!(
                    combat.combat_context,
                    CombatContext::VolkarePursuit | CombatContext::GhostlyAttack
                ) {
                    if let Some(tid) = token_id {
                        let enemy_id = enemy_id_from_token(tid);
                        if let Some(color) =
                            mk_data::enemies::get_enemy(&enemy_id).map(|def| def.color)
                        {
                            pursuit_tokens_to_discard.push((tid.clone(), color));
                        }
                    }
                }
            }
            CombatEnemyOrigin::VolkarePersonal { .. }
            | CombatEnemyOrigin::FactionLeader { .. }
            | CombatEnemyOrigin::SummonedReturned => {}
        }
    }

    let defeated_garrison_fame: u32 = combat
        .enemies
        .iter()
        .filter(|e| e.is_required_for_conquest && e.is_defeated && !e.is_summoned() && !e.is_volkare())
        .filter_map(|enemy| {
            let def = crate::combat_resolution::enemy_definition(enemy)?;
            let mut fame = crate::combat::combat_enemy_defeat_fame(
                enemy,
                def,
                scenario_config,
                combat.fame_multiplier,
            );
            if let Some(ic) = combat.interactive_combat.as_ref() {
                if enemy.instance_id == ic.target_enemy_instance_id
                    && ic.reveal_status == InteractiveCombatRevealStatus::Revealed
                    && ic.grants_fame_bonus()
                    && ic.bonus_fame_settled
                {
                    fame += 1;
                }
            }
            Some(fame)
        })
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

    let any_leader_survived = combat.enemies.iter().any(|e| {
        matches!(
            e.origin,
            CombatEnemyOrigin::FactionLeader { hex_coord, .. }
                if hex_coord == combat.combat_hex_coord
        ) && !e.is_defeated
    });

    CombatEndSummary {
        site_conquered,
        any_leader_survived,
        all_non_summoned_defeated,
        all_volkare_troops_defeated,
        city_shield_owners,
        combat_hex_coord: combat.combat_hex_coord,
        maze_path: combat.maze_path,
        combat_context: combat.combat_context,
        fame_gained: combat.fame_gained,
        defeated_garrison_fame,
        has_any_required,
        is_at_fortified_site: combat.is_at_fortified_site
            && !matches!(
                combat.combat_context,
                CombatContext::Incantation
                    | CombatContext::VolkarePursuit
                    | CombatContext::GhostlyAttack
            ),
        assault_origin: combat.assault_origin,
        defeated_map_tokens_by_hex,
        failure_discard_tokens_by_hex,
        summoned_tokens_to_discard,
        defeated_volkare_tokens,
        defeated_pursuers,
        surviving_pursuer_ids,
        incantation_tokens_to_discard,
        incantation_crystal_rolls,
        pursuit_tokens_to_discard,
        pursuit_defeated_any,
        participant_player_ids,
    }
}

struct ReconciledCombatTokens {
    eliminated_volkare_tokens: Vec<(EnemyTokenId, EnemyColor)>,
    defeated_rampaging_elementalists: u32,
}

/// Remove defeated and failed temporary map tokens, handle Spawning Grounds replacement
/// and rampaging reputation bonuses, discard summoned tokens, and eliminate defeated
/// Volkare army tokens. Returns eliminated Volkare tokens and defeated rampaging
/// Elementalist count (when `free_explore_on_elementalist_defeat` is enabled).
fn reconcile_combat_tokens(
    state: &mut GameState,
    player_idx: usize,
    summary: &CombatEndSummary,
) -> ReconciledCombatTokens {
    let track_free_explores = state.scenario_config.free_explore_on_elementalist_defeat;
    let mut defeated_rampaging_elementalists: u32 = 0;
    let mut held_counts: BTreeMap<EnemyTokenId, usize> = BTreeMap::new();
    for token_id in state
        .players
        .iter()
        .flat_map(|p| p.kept_enemy_tokens.iter().chain(&p.keepable_enemy_tokens))
        .filter_map(|t| t.token_id.as_ref())
    {
        *held_counts.entry(token_id.clone()).or_insert(0) += 1;
    }
    let mut discard_unless_held = |enemy_tokens: &mut EnemyTokenPiles,
                                   removed: &[(EnemyTokenId, EnemyColor)]| {
        for (token_id, color) in removed {
            if let Some(count) = held_counts.get_mut(token_id).filter(|c| **c > 0) {
                *count -= 1;
            } else {
                enemy_tokens.discard_token(*color, token_id);
            }
        }
    };

    // 1. Remove defeated map-linked tokens from their exact source hexes, discard them
    //    unless kept/keepable for Puppet Master, handle Spawning Grounds partial-defeat
    //    replacements, and update rampaging slots.
    for (hex_coord, defeated_tokens) in &summary.defeated_map_tokens_by_hex {
        let hex_key = hex_coord.key();
        if let Some(hex) = state.map.hexes.get_mut(&hex_key) {
            let to_remove =
                crate::combat::remove_enemy_tokens(&mut hex.enemies, defeated_tokens);
            discard_unless_held(&mut state.enemy_tokens, &to_remove);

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
                        if let Some(token) = state
                            .enemy_tokens
                            .draw_token(replacement_color, &mut state.rng)
                        {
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
            // Base game: Draconum +2, Marauding Orcs +1 once all matching-color tokens are gone.
            // Rampage! variants: retain all rampaging slots while any token remains on the hex,
            // award per-token reputation immediately (+2 Red, +1 Green/Brown), and record the
            // original slot(s) in `defeated_rampaging_hexes` only once the hex is fully cleared.
            if !to_remove.is_empty() && !hex.rampaging_enemies.is_empty() {
                if track_free_explores {
                    for (token_id, color) in &to_remove {
                        let matches_rampaging = hex
                            .rampaging_enemies
                            .iter()
                            .any(|r| rampaging_enemy_color(*r) == *color);
                        let is_elementalist = mk_data::enemies::get_enemy(&enemy_id_from_token(token_id))
                            .is_some_and(|d| d.faction == Some(mk_types::enums::Faction::Elementalist));
                        if matches_rampaging && is_elementalist {
                            defeated_rampaging_elementalists += 1;
                        }
                    }
                }
                let mut rampaging_rep_delta: i32 = 0;
                if state.scenario_config.rampage_variant == RampageVariant::None {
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
                } else {
                    for &(_, color) in &to_remove {
                        rampaging_rep_delta += match color {
                            EnemyColor::Red => 2,
                            EnemyColor::Green | EnemyColor::Brown => 1,
                            _ => 0,
                        };
                    }
                    if hex.enemies.is_empty() {
                        let cleared_slots = hex.rampaging_enemies.drain(..).collect();
                        state
                            .map
                            .defeated_rampaging_hexes
                            .insert(hex_key.clone(), cleared_slots);
                    }
                }
                if rampaging_rep_delta > 0 {
                    state.players[player_idx].reputation =
                        (state.players[player_idx].reputation as i32 + rampaging_rep_delta).clamp(
                            i32::from(mk_data::sites::MIN_REPUTATION),
                            i32::from(mk_data::sites::MAX_REPUTATION),
                        ) as i8;
                }
            }
        }
    }

    // 2. If discard_enemies_on_failure is set, remove and discard any undefeated
    //    map-linked enemies from the primary combat hex (e.g., Dungeon/Tomb/BurnMonastery/
    //    OtherPlayerFortifiedSite temporary garrison), without touching other hexes or triggering
    //    Spawning Grounds replacement or rampaging reputation bonuses.
    for (hex_coord, discard_tokens) in &summary.failure_discard_tokens_by_hex {
        if let Some(hex) = state.map.hexes.get_mut(&hex_coord.key()) {
            crate::combat::remove_and_discard_enemy_tokens(
                &mut hex.enemies,
                &mut state.enemy_tokens,
                discard_tokens,
            );
        }
    }

    // Secret Dungeon/Tomb failure replacement: draw a fresh face-down token onto the hex.
    if !summary.site_conquered {
        if let Some(hex_coord) = summary.combat_hex_coord {
            let secret_site_to_refill = state
                .map
                .hexes
                .get(&hex_coord.key())
                .filter(|h| h.enemies.is_empty())
                .and_then(|h| h.site.as_ref())
                .filter(|s| {
                    s.is_secret
                        && !s.is_conquered
                        && matches!(s.site_type, SiteType::Dungeon | SiteType::Tomb)
                })
                .map(|s| s.site_type);
            if let Some(secret_site) = secret_site_to_refill {
                crate::dungeon_lords::draw_secret_site_enemy(state, hex_coord, secret_site);
            }
        }
    }

    // 3. Discard any summoned enemy tokens still in combat (defeated or remaining)
    //    without touching map hexes.
    for (token_id, color) in &summary.summoned_tokens_to_discard {
        state.enemy_tokens.discard_token(*color, token_id);
    }

    // 3b. Discard all Druid Nights Incantation enemy tokens (defeated and undefeated alike).
    if !summary.incantation_tokens_to_discard.is_empty() {
        discard_unless_held(&mut state.enemy_tokens, &summary.incantation_tokens_to_discard);
    }

    // 3c. Discard all Volkare's Camp Hunting Stragglers tokens (defeated and surviving alike).
    if !summary.pursuit_tokens_to_discard.is_empty() {
        discard_unless_held(&mut state.enemy_tokens, &summary.pursuit_tokens_to_discard);
    }

    // 4. Remove defeated pursuing enemies & discard their tokens (unless kept for Puppet Master),
    //    awarding rampaging reputation bonuses for Pursuit Variant pursuers;
    //    flip surviving pursuing enemies face-down in place so they recover next turn.
    if !summary.defeated_pursuers.is_empty() {
        let mut to_discard = Vec::with_capacity(summary.defeated_pursuers.len());
        let mut rampaging_rep_delta: i32 = 0;
        for (pursuer_id, token_id, color) in &summary.defeated_pursuers {
            if let Some(pos) = state
                .pursuing_enemies
                .iter()
                .position(|p| p.id == *pursuer_id)
            {
                if let Some(rampaging_type) = state.pursuing_enemies[pos].rampaging_type {
                    rampaging_rep_delta += rampaging_reputation_bonus(rampaging_type);
                    if track_free_explores
                        && mk_data::enemies::get_enemy(&enemy_id_from_token(token_id))
                            .is_some_and(|d| d.faction == Some(mk_types::enums::Faction::Elementalist))
                    {
                        defeated_rampaging_elementalists += 1;
                    }
                }
                state.pursuing_enemies.remove(pos);
                to_discard.push((token_id.clone(), *color));
            }
        }
        if rampaging_rep_delta > 0 {
            state.players[player_idx].reputation =
                (state.players[player_idx].reputation as i32 + rampaging_rep_delta).clamp(
                    i32::from(mk_data::sites::MIN_REPUTATION),
                    i32::from(mk_data::sites::MAX_REPUTATION),
                ) as i8;
        }
        discard_unless_held(&mut state.enemy_tokens, &to_discard);
    }
    for &pursuer_id in &summary.surviving_pursuer_ids {
        if let Some(p) = state
            .pursuing_enemies
            .iter_mut()
            .find(|p| p.id == pursuer_id)
        {
            p.is_flipped = true;
        }
    }

    // 5. Permanently remove defeated Volkare troops from Volkare's army and discard them
    //    unless kept/keepable for Puppet Master.
    let eliminated_volkare_tokens = if summary.defeated_volkare_tokens.is_empty() {
        Vec::new()
    } else if let Some(army) = state.volkare.as_mut().and_then(|v| v.army.as_mut()) {
        let removed = crate::combat::remove_enemy_tokens(
            &mut army.tokens,
            &summary.defeated_volkare_tokens,
        );
        discard_unless_held(&mut state.enemy_tokens, &removed);
        removed
    } else {
        Vec::new()
    };

    ReconciledCombatTokens {
        eliminated_volkare_tokens,
        defeated_rampaging_elementalists,
    }
}

/// Mirror `is_conquered` and `owner` from a Megapolis anchor hex onto its partner hex.
pub(crate) fn sync_megapolis_conquest_state(state: &mut GameState, anchor_coord: HexCoord) {
    let Some(partner_coord) = state
        .cities
        .get(&anchor_coord.key())
        .and_then(|c| c.partner_coord)
    else {
        return;
    };
    let Some((is_conquered, owner)) = state
        .map
        .hexes
        .get(&anchor_coord.key())
        .and_then(|h| h.site.as_ref())
        .map(|s| (s.is_conquered, s.owner.clone()))
    else {
        return;
    };
    if let Some(partner_site) = state
        .map
        .hexes
        .get_mut(&partner_coord.key())
        .and_then(|h| h.site.as_mut())
    {
        partner_site.is_conquered = is_conquered;
        partner_site.owner = owner;
    }
}

pub(crate) fn check_city_conquered_scenario_end(state: &mut GameState) {
    if state.scenario_end_triggered
        || state.scenario_config.end_trigger != ScenarioEndTrigger::CityConquered
    {
        return;
    }
    if crate::scoring::city_objective_completed(state) {
        state.scenario_end_triggered = true;
        state.final_turns_remaining = Some(final_turns_after_scenario_objective(state));
    }
}

pub(crate) fn check_mines_liberation_scenario_end(state: &mut GameState) {
    if state.scenario_end_triggered
        || state.scenario_config.end_trigger != ScenarioEndTrigger::TilesRevealedAndMinesLiberated
    {
        return;
    }
    if crate::scoring::are_all_tiles_revealed_and_mines_liberated(state) {
        state.scenario_end_triggered = true;
        state.final_turns_remaining = Some(final_turns_after_scenario_objective(state));
    }
}

/// Druid Nights Trigger A: when every player completes an Incantation during the final Night,
/// set `final_turns_remaining = players.len() + 1` so every player (including the triggering
/// player) gets one more full turn after the current turn ends.
pub(crate) fn check_druid_nights_scenario_end(state: &mut GameState) {
    if state.scenario_end_triggered
        || state.scenario_config.end_trigger != ScenarioEndTrigger::DruidNights
    {
        return;
    }
    if state.round == state.scenario_config.total_rounds
        && state.night_incantation_players.len() == state.players.len()
    {
        state.scenario_end_triggered = true;
        state.final_turns_remaining = Some(final_turns_after_scenario_objective(state));
    }
}

/// Camp shield formula (#499): 1 Shield per Red or White troop defeated,
/// plus 1 Shield per 2 Gray or Green troops defeated (rounded down).
pub(crate) fn compute_camp_shields(troops_defeated: &[(EnemyTokenId, EnemyColor)]) -> usize {
    let mut elite = 0usize;
    let mut common = 0usize;
    for &(_, color) in troops_defeated {
        match color {
            EnemyColor::Red | EnemyColor::White => elite += 1,
            EnemyColor::Gray | EnemyColor::Green => common += 1,
            EnemyColor::Brown | EnemyColor::Violet => {}
        }
    }
    elite + common / 2
}

/// Mark Volkare's Camp conquered, resolve Camp Leader from `camp_hex.shield_tokens`,
/// and evaluate the `CityConquered` end trigger (#499).
pub(crate) fn finalize_volkare_camp_conquest(state: &mut GameState, camp_coord: HexCoord) {
    let Some(camp) = state.volkare_camp.as_mut() else {
        return;
    };
    if camp.is_conquered || camp.coord != camp_coord {
        return;
    }
    camp.is_conquered = true;
    if let Some(hex) = state.map.hexes.get_mut(&camp_coord.key()) {
        let leader = crate::end_turn::resolve_city_leader(&hex.shield_tokens).cloned();
        if let Some(ref mut site) = hex.site {
            site.is_conquered = true;
            site.owner = leader;
        }
    }
    check_city_conquered_scenario_end(state);
}

/// Apply context-specific site conquest ownership, shield tokens, and special rewards.
fn resolve_site_conquest(
    state: &mut GameState,
    player_idx: usize,
    summary: &CombatEndSummary,
    eliminated_volkare_tokens: &[(EnemyTokenId, EnemyColor)],
    defer_coop_city_resolution: bool,
    defer_volkare_coop_resolution: bool,
) -> CombatEndOutcomes {
    let mut outcomes = CombatEndOutcomes::default();
    let player_id = state.players[player_idx].id.clone();

    match summary.combat_context {
        CombatContext::DestroyedCity => {
            if !summary.site_conquered {
                outcomes.withdraw_to = summary.assault_origin;
            } else if let Some(coord) = summary.combat_hex_coord {
                if let Some(site_type) = claim_single_shield_site(state, player_idx, coord) {
                    state.players[player_idx].relic_pieces += 1;
                    state.event_buffer.push(mk_types::events::GameEvent::SiteConquered {
                        player_id,
                        site_type,
                    });
                    check_city_conquered_scenario_end(state);
                }
            }
        }
        CombatContext::LiberateLocation => {
            if summary.site_conquered {
                let coord = summary.combat_hex_coord.expect("liberation combat location");
                let key = coord.key();
                let location = state.map.liberation_sites.get_mut(&key).expect("marked location");
                // Existing map guards fight before any deferred batch. A leader
                // fighting alone can still be defeated when the pile is empty.
                if !location.pending_spawns.is_empty()
                    && summary.defeated_map_tokens_by_hex.iter().any(|(hex, _)| *hex == coord)
                {
                    return outcomes;
                }
                crate::liberation::complete_liberation(state, player_idx, coord);
            } else {
                outcomes.withdraw_to = summary.assault_origin;
            }
        }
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
                            state
                                .ruins_tokens
                                .discard_token((), &ruins_token.token_id);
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
        CombatContext::OtherPlayerFortifiedSite => {
            let site_conquered = if summary.has_any_required {
                summary.site_conquered
            } else {
                summary.all_non_summoned_defeated
            };
            // Half fame (rounded up) for the Keep/Mage Tower garrison only: subtract any
            // excess above `defeated_garrison_fame.div_ceil(2)` from the actual post-cap
            // Fame attributed specifically to garrison defeats so provoked rampaging
            // enemy Fame is never reduced under a Magical Seal cap.
            // Applies on BOTH full victory AND partial-defeat retreat (Conquer & Hold).
            let (garrison_awarded, target_half_fame) = if summary.has_any_required {
                (
                    state.combat_garrison_fame_gained,
                    summary.defeated_garrison_fame.div_ceil(2),
                )
            } else {
                (summary.fame_gained, summary.fame_gained.div_ceil(2))
            };
            let reduction = garrison_awarded.saturating_sub(target_half_fame);
            if reduction > 0 {
                state.players[player_idx].fame -= reduction as i32;
            }
            if site_conquered {
                if let Some(hex_coord) = summary.combat_hex_coord {
                    if let Some(hex) = state.map.hexes.get_mut(&hex_coord.key()) {
                        if let Some(ref mut site) = hex.site {
                            site.owner = Some(player_id.clone());
                        }
                        hex.shield_tokens.clear();
                        hex.shield_tokens.push(player_id);
                    }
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
                            if !defer_coop_city_resolution && summary.site_conquered {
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
                    } else if summary.site_conquered && !defer_coop_city_resolution {
                        outcomes.conquered_site_type =
                            claim_single_shield_site(state, player_idx, hex_coord);
                    }
                }
            }
            if outcomes.conquered_site_type == Some(SiteType::City) {
                if let Some(hex_coord) = summary.combat_hex_coord {
                    sync_megapolis_conquest_state(state, hex_coord);
                }
                check_city_conquered_scenario_end(state);
            }
            if matches!(
                outcomes.conquered_site_type,
                Some(SiteType::Dungeon | SiteType::Tomb)
            ) {
                crate::dungeon_lords::check_dungeon_lords_scenario_end(state);
            }
            if !defer_coop_city_resolution
                && !summary.site_conquered
                && (summary.is_at_fortified_site || summary.any_leader_survived)
            {
                outcomes.withdraw_to = summary.assault_origin;
            }
        }
        CombatContext::Volkare => {
            // Fighting Volkare never conquers a regular site. When assaulting an
            // unconquered Volkare's Camp (#499), place Camp assault shields
            // chronologically per combat leg so coop tie-break order matches combat order.
            let camp_coord = state
                .volkare_camp
                .as_ref()
                .filter(|c| !c.is_conquered && Some(c.coord) == summary.combat_hex_coord)
                .map(|c| c.coord);
            if let Some(coord) = camp_coord {
                let shield_count = compute_camp_shields(eliminated_volkare_tokens);
                if shield_count > 0 {
                    if let Some(hex) = state.map.hexes.get_mut(&coord.key()) {
                        for _ in 0..shield_count {
                            hex.shield_tokens.push(player_id.clone());
                        }
                    }
                }
            }
            // During Volkare Cooperative Combat, withdrawal, defeat removal, and camp
            // conquest finalization are deferred until all legs finish in
            // `volkare_coop::on_leg_combat_ended`.
            if !defer_volkare_coop_resolution {
                if !summary.all_volkare_troops_defeated && summary.assault_origin.is_some() {
                    outcomes.withdraw_to = summary.assault_origin;
                }
                if state
                    .volkare
                    .as_ref()
                    .and_then(|v| v.army.as_ref())
                    .is_some_and(VolkareArmyState::is_defeated)
                {
                    crate::volkare::remove_volkare_from_map(state);
                    if let Some(coord) = camp_coord {
                        finalize_volkare_camp_conquest(state, coord);
                    }
                }
            }
        }
        CombatContext::VolkarePursuit => {
            // Hunting Stragglers marks `pursued_hexes` separately from `hex.shield_tokens`
            // so pursuit shields on `camp_coord` never collide with Camp assault shields.
            if summary.pursuit_defeated_any {
                if let (Some(coord), Some(camp)) =
                    (summary.combat_hex_coord, state.volkare_camp.as_mut())
                {
                    camp.pursued_hexes.entry(coord.key()).or_insert(player_id);
                }
            }
        }
        CombatContext::Pursuit | CombatContext::Incantation | CombatContext::GhostlyAttack => {
            // Standalone Pursuit / Druid Nights Incantation / Ghostly Attack combat never conquers a site or withdraws the Hero.
        }
        CombatContext::MazeOrLabyrinth => {
            if summary.all_non_summoned_defeated {
                if let (Some(hex_coord), Some(maze_path)) =
                    (summary.combat_hex_coord, summary.maze_path)
                {
                    let hex_key = hex_coord.key();
                    let site_type = state
                        .map
                        .hexes
                        .get(&hex_key)
                        .and_then(|h| h.site.as_ref())
                        .map(|s| s.site_type);
                    let path_shields = state
                        .map
                        .maze_path_shields
                        .entry(hex_key.clone())
                        .or_default();
                    if let std::collections::btree_map::Entry::Vacant(e) =
                        path_shields.entry(maze_path)
                    {
                        e.insert(player_id.clone());
                        let all_conquered = path_shields.len() >= MazePath::ALL.len();
                        if let Some(hex) = state.map.hexes.get_mut(&hex_key) {
                            hex.shield_tokens.push(player_id);
                            if all_conquered {
                                if let Some(ref mut site) = hex.site {
                                    site.is_conquered = true;
                                }
                            }
                        }
                        if let Some(st) = site_type {
                            outcomes.maze_reward =
                                mk_data::sites::maze_labyrinth_reward(st, maze_path);
                        }
                    }
                }
            }
        }
    }

    outcomes
}

/// Mark a single-shield site conquered by `player_idx`, place their Shield, and apply any
/// Mines Liberation Reputation bonus. Returns the newly conquered `SiteType`, if any.
fn claim_single_shield_site(
    state: &mut GameState,
    player_idx: usize,
    hex_coord: HexCoord,
) -> Option<SiteType> {
    let player_id = state.players[player_idx].id.clone();
    let mut conquered_site_type = None;
    let mut conquered_mine_rep: i32 = 0;
    if let Some(hex) = state.map.hexes.get_mut(&hex_coord.key()) {
        let tile_id = hex.tile_id;
        if let Some(ref mut site) = hex.site {
            if !site.is_conquered {
                site.is_conquered = true;
                site.owner = Some(player_id.clone());
                conquered_site_type = Some(site.site_type);
                hex.shield_tokens.push(player_id);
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
    }
    if conquered_mine_rep > 0 {
        state.players[player_idx].reputation =
            (state.players[player_idx].reputation as i32 + conquered_mine_rep).clamp(
                i32::from(mk_data::sites::MIN_REPUTATION),
                i32::from(mk_data::sites::MAX_REPUTATION),
            ) as i8;
    }
    conquered_site_type
}

fn queue_conquered_site_reward(state: &mut GameState, player_idx: usize, site_type: SiteType) {
    let suppress_mage_tower_spell =
        site_type == SiteType::MageTower && state.scenario_config.mage_tower_no_conquest_spell;
    if !suppress_mage_tower_spell {
        if let Some(reward) = conquest_reward(site_type) {
            sites::defer_combat_reward(state, player_idx, reward);
        }
    }
}

/// Complete conquest of a non-city site (e.g. a Keep or Mage Tower cleared during a
/// cooperative Faction Leader assault) for `player_idx`, including any conquest reward.
pub(crate) fn conquer_non_city_site(
    state: &mut GameState,
    player_idx: usize,
    hex_coord: HexCoord,
) {
    if let Some(site_type) = claim_single_shield_site(state, player_idx, hex_coord) {
        check_mines_liberation_scenario_end(state);
        crate::dungeon_lords::check_dungeon_lords_scenario_end(state);
        queue_conquered_site_reward(state, player_idx, site_type);
    }
}

/// Move one Faction Leader's level marker: down to the highest level without a Shield,
/// or off the dial once level 1 is marked. Idempotent; Shield marks are kept for later
/// combats and end-of-game scoring.
pub(crate) fn settle_faction_leader(state: &mut GameState, faction: Faction) {
    let Some(leader) = state.faction_leaders.get_mut(&faction) else {
        return;
    };
    match leader.next_unmarked_level() {
        Some(level) => leader.current_level = level,
        None => {
            leader.defeated = true;
            leader.current_level = 0;
            leader.position = None;
        }
    }
}

/// Move each fought Faction Leader's level marker now that combat is over. During a
/// cooperative assault the marker only moves once the last participant finishes
/// (`finalize_cooperative_assault` settles it when the last participant skips entry).
fn settle_faction_leaders_combat_end(state: &mut GameState) {
    if state
        .cooperative_assault
        .as_ref()
        .is_some_and(|coop| coop.active_participant_idx + 1 < coop.participants.len())
    {
        return;
    }
    let Some(combat) = state.combat.as_deref() else {
        return;
    };
    let factions: BTreeSet<Faction> = combat
        .enemies
        .iter()
        .filter_map(|enemy| match enemy.origin {
            CombatEnemyOrigin::FactionLeader { faction, .. } => Some(faction),
            _ => None,
        })
        .collect();
    for faction in factions {
        settle_faction_leader(state, faction);
    }
}

/// End combat: remove defeated enemies from map hex, discard tokens, clean up state.
pub(super) fn end_combat(
    state: &mut GameState,
    player_idx: usize,
) -> Option<crate::end_turn::EndTurnResult> {
    // Reveal any still-hidden Interactive Combat die and settle deferred `+1` Fame BEFORE
    // capturing `fame_before_end_combat` so `completed_combat.total_fame` never double-counts it.
    let reveal_event = state.combat.as_deref_mut().and_then(|combat| {
        let phase = combat.phase;
        let ic = combat.interactive_combat.as_mut()?;
        if ic.reveal_status == InteractiveCombatRevealStatus::Revealed {
            return None;
        }
        ic.reveal_status = InteractiveCombatRevealStatus::Revealed;
        Some(mk_types::events::GameEvent::InteractiveCombatDieRevealed {
            fighting_player_id: state.players[player_idx].id.clone(),
            phase,
            revealed_color: ic.selected_color,
        })
    });
    if let Some(event) = reveal_event {
        state.event_buffer.push(event);
    }
    crate::combat::settle_interactive_combat_bonus_fame(state, player_idx);

    let fame_before_end_combat = state.players[player_idx].fame;
    let summary = state
        .combat
        .as_deref()
        .map(|combat| summarize_combat_end(combat, &state.scenario_config));

    let defer_coop_city_resolution = summary.as_ref().is_some_and(|s| {
        s.combat_context == CombatContext::CooperativeAssault
    }) && state.cooperative_assault.is_some();
    let defer_volkare_coop_resolution = summary
        .as_ref()
        .is_some_and(|s| s.combat_context == CombatContext::Volkare)
        && state.pending_volkare_coop.is_some();

    let (
        outcomes,
        combat_context,
        participant_player_ids,
        eliminated_volkare_tokens,
        defeated_rampaging_elementalists,
    ) = if let Some(ref summary) = summary {
        let reconciled = reconcile_combat_tokens(state, player_idx, summary);
        let outcomes = resolve_site_conquest(
            state,
            player_idx,
            summary,
            &reconciled.eliminated_volkare_tokens,
            defer_coop_city_resolution,
            defer_volkare_coop_resolution,
        );
        check_mines_liberation_scenario_end(state);
        (
            outcomes,
            Some(summary.combat_context),
            summary.participant_player_ids.clone(),
            reconciled.eliminated_volkare_tokens,
            reconciled.defeated_rampaging_elementalists,
        )
    } else {
        (CombatEndOutcomes::default(), None, Vec::new(), Vec::new(), 0)
    };

    if outcomes.burn_monastery_reward {
        sites::defer_combat_reward(state, player_idx, SiteReward::Artifact { count: 1 });
    }
    if let Some(reward) = outcomes.ruins_reward {
        sites::defer_combat_reward(state, player_idx, reward);
    }
    if let Some(reward) = outcomes.maze_reward {
        sites::defer_combat_reward(state, player_idx, reward);
    }
    if let Some(site_type) = outcomes.conquered_site_type {
        queue_conquered_site_reward(state, player_idx, site_type);
    }
    if defeated_rampaging_elementalists > 0 {
        sites::queue_free_explores(state, player_idx, defeated_rampaging_elementalists);
    }

    // Dueling: award fame bonus if target defeated without unit involvement
    skills_complex::resolve_dueling_fame_bonus(state, player_idx);

    let end_combat_fame_delta =
        i64::from(state.players[player_idx].fame) - i64::from(fame_before_end_combat);
    let volkare_army_defeated = state
        .volkare
        .as_ref()
        .and_then(|v| v.army.as_ref())
        .is_some_and(VolkareArmyState::is_defeated);
    state.completed_combat = state.combat.as_deref().map(|combat| {
        let total_fame = (i64::from(combat.fame_gained) + end_combat_fame_delta).max(0) as u32;
        let all_volkare_troops_defeated = summary
            .as_ref()
            .is_some_and(|s| s.all_volkare_troops_defeated);
        completed_combat(
            combat,
            &state.players[player_idx],
            all_volkare_troops_defeated,
            total_fame,
            eliminated_volkare_tokens,
            volkare_army_defeated,
        )
    });

    // Vampiric Chalice: discard up to min(enemies_defeated, 4) wounds strictly from hand.
    if combat_context != Some(CombatContext::GhostlyAttack) {
        if let Some(cc) = state.completed_combat.as_ref() {
            let enemies_defeated = cc.enemies_defeated;
            let chalice_player_ids: Vec<PlayerId> = state
                .active_modifiers
                .iter()
                .filter(|m| {
                    matches!(
                        m.effect,
                        mk_types::modifier::ModifierEffect::VampiricChalicePending
                    )
                })
                .map(|m| m.created_by_player_id.clone())
                .collect();
            for chalice_pid in chalice_player_ids {
                if let Some(p_idx) = state.players.iter().position(|p| p.id == chalice_pid) {
                    crate::faction_tokens::discard_wounds_from_hand_for_chalice(
                        &mut state.players[p_idx],
                        enemies_defeated,
                    );
                }
            }
        }
    }

    // Expire combat-duration modifiers
    crate::modifiers::expire_modifiers_combat(&mut state.active_modifiers);

    settle_faction_leaders_combat_end(state);
    crate::faction_scenarios::check_faction_leader_scenario_end(state);

    // Clear combat state
    state.combat = None;
    state.combat_garrison_fame_gained = 0;

    for (idx, player) in state.players.iter_mut().enumerate() {
        let is_active_player = idx == player_idx;
        let is_participant = is_active_player || participant_player_ids.contains(&player.id);
        if is_participant {
            player.combat_accumulator = Default::default();
            crate::combat::clear_attack_defeat_trackers(player);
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
                // Free assault return removes the failed assault destination so Forced
                // Withdrawal at EndTurn only backtracks from `origin` (never charges a Wound
                // for returning from Volkare or a fortified site).
                if player.turn_move_history.len() >= 2
                    && player.turn_move_history[player.turn_move_history.len() - 2] == origin
                {
                    player.turn_move_history.pop();
                }
            }
        }
    }

    if combat_context == Some(CombatContext::CooperativeAssault) {
        if state.cooperative_assault.is_some() {
            let city_coord = state.cooperative_assault.as_ref().map(|c| c.city_coord);
            let defeated_city_tokens: Vec<EnemyTokenId> = summary
                .as_ref()
                .zip(city_coord)
                .and_then(|(s, coord)| {
                    s.defeated_map_tokens_by_hex
                        .iter()
                        .find(|(h, _)| *h == coord)
                        .map(|(_, tokens)| tokens.clone())
                })
                .unwrap_or_default();
            crate::cooperative_assault::advance_or_finalize_after_combat(
                state,
                player_idx,
                &defeated_city_tokens,
            );
        } else {
            crate::cooperative_assault::begin_post_assault_end_turn(
                state,
                player_idx,
                &participant_player_ids,
            );
        }
    }

    if let Some(ref summary) = summary {
        if summary.incantation_crystal_rolls > 0 {
            state.players[player_idx].pending_incantation_crystal_rolls +=
                summary.incantation_crystal_rolls;
        }
        if summary.combat_context == CombatContext::Incantation {
            check_druid_nights_scenario_end(state);
        }
    }

    if combat_context == Some(CombatContext::Volkare) {
        if state.pending_volkare_coop.is_some() {
            let volkare_outcome = state
                .completed_combat
                .as_ref()
                .and_then(|cc| cc.volkare_outcome.clone());
            return crate::volkare_coop::on_leg_combat_ended(state, player_idx, volkare_outcome);
        }
        let (troops_defeated_count, army_defeated) = state
            .completed_combat
            .as_ref()
            .and_then(|cc| cc.volkare_outcome.as_ref())
            .map_or((0, false), |o| (o.troops_defeated.len(), o.volkare_army_defeated));
        if let Some(attack) = state.pending_volkare_attack.as_mut() {
            let phase = attack.phase;
            let is_defense = matches!(
                phase,
                VolkareAttackPhase::InLimitedCombat | VolkareAttackPhase::InFullTurn
            );
            attack.combat_outcome = state.completed_combat.as_ref()?.volkare_outcome.clone();
            let full_turn_idxs: &[usize] = if phase == VolkareAttackPhase::InFullTurn {
                &[player_idx]
            } else {
                &[]
            };
            crate::volkare::record_volkare_combat_result(
                state,
                troops_defeated_count,
                army_defeated,
                is_defense,
                full_turn_idxs,
            );
            if phase == VolkareAttackPhase::InLimitedCombat {
                crate::end_turn::cleanup_limited_combat_turn(state, player_idx);
                return Some(crate::end_turn::finish_volkare_turn_and_advance(state));
            }
            return None;
        }
        crate::volkare::record_volkare_combat_result(
            state,
            troops_defeated_count,
            army_defeated,
            false,
            &[],
        );
    }
    if combat_context == Some(CombatContext::GhostlyAttack) {
        if let Some(phase) = state.pending_ghostly_attack.as_ref().map(|a| a.phase) {
            match phase {
                GhostlyAttackPhase::InLimitedCombat => {
                    crate::end_turn::cleanup_limited_combat_turn(state, player_idx);
                    let attack = state
                        .pending_ghostly_attack
                        .take()
                        .expect("validated pending ghostly attack");
                    if state.players[player_idx].pending.active.is_none() {
                        state.players[player_idx].pending.active = attack.stashed_turn_start_pending;
                    }
                    return Some(crate::end_turn::finish_ghostly_limited_combat(
                        state,
                        player_idx,
                        attack.turn_slot_initialized,
                    ));
                }
                GhostlyAttackPhase::InFullTurn => {
                    if let Some(stashed) = state
                        .pending_ghostly_attack
                        .as_mut()
                        .and_then(|a| a.stashed_turn_start_pending.take())
                    {
                        if state.players[player_idx].pending.active.is_none() {
                            state.players[player_idx].pending.active = Some(stashed);
                            crate::end_turn::refresh_or_clear_turn_start_tactic_pending(
                                state, player_idx,
                            );
                        }
                    }
                    return None;
                }
                GhostlyAttackPhase::AwaitingResponse => return None,
            }
        }
    }
    None
}

