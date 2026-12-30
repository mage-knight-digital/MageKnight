//! Site interactions: enter, interact, plunder, commerce, banners, rewards.

use mk_data::cards::{
    BANNER_CARD_IDS, CARD_BANNER_OF_COURAGE, CARD_BANNER_OF_FEAR, CARD_WOUND,
};
use mk_data::enemy_piles::{enemy_id_from_token, SUBSTITUTE_BROWN_TOKEN_ID};
use mk_data::offers::{take_from_offer, take_from_offer_at};
use mk_data::pile_helpers::TokenPileStore;
use mk_data::sites::{BURN_MONASTERY_REP_PENALTY, MIN_REPUTATION};
use mk_types::enums::*;
use arrayvec::ArrayVec;
use mk_types::events::GameEvent;
use mk_types::ids::{CardId, CombatInstanceId, EnemyTokenId, UnitInstanceId};
use mk_types::pending::{ActivePending, DeferredPending, SiteReward};
use mk_types::state::*;

use crate::undo::UndoStack;
use crate::{combat, commerce, mana};

use super::{ApplyError, ApplyResult};


// apply_undo delegated to turn_flow module

// =============================================================================
// Site interactions
// =============================================================================

pub(super) fn apply_begin_interaction(
    state: &mut GameState,
    player_idx: usize,
) -> Result<ApplyResult, ApplyError> {
    if crate::pvp::is_sharing_non_exempt_hex(state, player_idx) {
        return Err(ApplyError::InternalError(
            "BeginInteraction: cannot interact while sharing a non-exempt hex".into(),
        ));
    }
    let player_id = state.players[player_idx].id.clone();
    let site_type = crate::movement::player_site_type(state, player_idx).or_else(|| {
        state.players[player_idx]
            .position
            .and_then(|pos| crate::volkare::conquered_volkare_camp_at_or_adjacent(state, pos))
            .map(|_| SiteType::VolkaresCamp)
    });
    state.players[player_idx]
        .flags
        .insert(PlayerFlags::IS_INTERACTING);
    state.players[player_idx]
        .flags
        .insert(PlayerFlags::HAS_TAKEN_ACTION_THIS_TURN);
    Ok(ApplyResult {
        needs_reenumeration: true,
        game_ended: false,
        events: if let Some(st) = site_type {
            vec![GameEvent::SiteInteractionStarted {
                player_id,
                site_type: st,
            }]
        } else {
            Vec::new()
        },
    })
}

pub(super) fn apply_enter_site(
    state: &mut GameState,
    player_idx: usize,
    undo_stack: &mut UndoStack,
) -> Result<ApplyResult, ApplyError> {
    if crate::pvp::is_sharing_non_exempt_hex(state, player_idx) {
        return Err(ApplyError::InternalError(
            "EnterSite: cannot enter site while sharing a non-exempt hex".into(),
        ));
    }
    let player_pos = state.players[player_idx]
        .position
        .ok_or_else(|| ApplyError::InternalError("EnterSite: player has no position".into()))?;

    let hex_key = player_pos.key();
    let hex_state = state
        .map
        .hexes
        .get(&hex_key)
        .ok_or_else(|| ApplyError::InternalError("EnterSite: hex not found".into()))?;

    let site = hex_state
        .site
        .as_ref()
        .ok_or_else(|| ApplyError::InternalError("EnterSite: no site on hex".into()))?;

    let site_type = site.site_type;

    if crate::liberation::is_location_unliberated(state, player_pos) {
        crate::liberation::enter(state, player_idx, player_pos)
            .map_err(|e| ApplyError::InternalError(format!("EnterSite: liberation failed: {e:?}")))?;
        state.players[player_idx].flags.insert(PlayerFlags::HAS_TAKEN_ACTION_THIS_TURN);
        undo_stack.set_checkpoint();
        return Ok(ApplyResult {
            needs_reenumeration: true,
            game_ended: false,
            events: Vec::new(),
        });
    }

    if matches!(site_type, SiteType::Maze | SiteType::Labyrinth) {
        let hex_key = player_pos.key();
        let path_shields = state.map.maze_path_shields.get(&hex_key);
        let player_id = &state.players[player_idx].id;
        if path_shields.is_some_and(|m| m.values().any(|owner| owner == player_id)) {
            return Err(ApplyError::InternalError(
                "EnterSite: player already has a shield on this Maze/Labyrinth".into(),
            ));
        }
        if path_shields.is_some_and(|m| m.len() >= MazePath::ALL.len()) {
            return Err(ApplyError::InternalError(
                "EnterSite: all paths in this Maze/Labyrinth are already conquered".into(),
            ));
        }
        let enemies_cfg = mk_data::sites::adventure_site_enemies(site_type)
            .ok_or_else(|| ApplyError::InternalError("EnterSite: missing Maze enemy config".into()))?;
        if !crate::legal_actions::sites::pile_has_tokens(state, enemies_cfg.color, enemies_cfg.count) {
            return Err(ApplyError::InternalError(
                "EnterSite: no enemy tokens available for Maze/Labyrinth".into(),
            ));
        }

        state.players[player_idx]
            .flags
            .insert(PlayerFlags::HAS_TAKEN_ACTION_THIS_TURN);

        let ready_unwounded: Vec<usize> = state.players[player_idx]
            .units
            .iter()
            .enumerate()
            .filter(|(_, u)| u.state == UnitState::Ready && !u.wounded)
            .map(|(i, _)| i)
            .collect();

        if !ready_unwounded.is_empty() {
            let mut eligible_unit_indices = Vec::with_capacity(1 + ready_unwounded.len());
            eligible_unit_indices.push(None);
            eligible_unit_indices.extend(ready_unwounded.into_iter().map(Some));
            let options = vec![mk_types::effect::CardEffect::Noop; eligible_unit_indices.len()];
            state.players[player_idx].pending.active = Some(ActivePending::Choice(
                mk_types::pending::PendingChoice {
                    card_id: None,
                    skill_id: None,
                    unit_instance_id: None,
                    options,
                    continuation: Vec::new(),
                    movement_bonus_applied: false,
                    resolution: mk_types::pending::ChoiceResolution::MazeUnitSelect {
                        hex_coord: player_pos,
                        site_type,
                        eligible_unit_indices,
                    },
                },
            ));
        } else {
            let baseline = state.players[player_idx].move_points;
            state.players[player_idx].maze_entry = Some(MazeEntryState {
                hex_coord: player_pos,
                site_type,
                chosen_unit_instance_id: None,
                baseline_move_points: baseline,
            });
        }

        return Ok(ApplyResult {
            needs_reenumeration: true,
            game_ended: false,
            events: Vec::new(),
        });
    }

    // Determine enemy tokens for combat
    let enemy_tokens: Vec<EnemyTokenId>;

    if site_type == SiteType::AncientRuins {
        // Ancient Ruins: enemies persist on the hex until defeated.
        // If enemies already exist from a previous retreat, use those.
        // Only draw fresh enemies on first entry.
        let hex_has_enemies = !hex_state.enemies.is_empty();

        if hex_has_enemies {
            // Re-entry: fight the same enemies still on the hex
            enemy_tokens = hex_state.enemies.iter().map(|e| e.token_id.clone()).collect();
        } else {
            // First entry: draw enemies from the ruins token's color list
            let ruins_token_id = hex_state
                .ruins_token
                .as_ref()
                .map(|t| t.token_id.clone())
                .ok_or_else(|| ApplyError::InternalError("EnterSite: no ruins token on hex".into()))?;

            let enemy_token = match mk_data::ruins_tokens::get_ruins_token(ruins_token_id.as_str()) {
                Some(mk_data::ruins_tokens::RuinsTokenDef::Enemy(e)) => *e,
                _ => {
                    return Err(ApplyError::InternalError(
                        "EnterSite: ruins token is not an enemy token".into(),
                    ));
                }
            };

            // Validate all required enemy token counts up front before mutating any piles or RNG.
            if !crate::legal_actions::sites::piles_have_tokens_for_colors(
                state,
                enemy_token.enemy_colors,
            ) {
                return Err(ApplyError::InternalError(
                    "EnterSite: insufficient enemy tokens available for ruins".into(),
                ));
            }

            // Draw one enemy per color from the token definition
            let mut drawn = Vec::new();
            for &color in enemy_token.enemy_colors {
                let token = state
                    .enemy_tokens
                    .draw_token(color, &mut state.rng)
                    .ok_or_else(|| {
                        ApplyError::InternalError(format!(
                            "EnterSite: no {:?} enemy tokens available for ruins",
                            color
                        ))
                    })?;
                drawn.push(token);
            }

            // Place drawn tokens onto hex
            let hex = state.map.hexes.get_mut(&hex_key).ok_or_else(|| ApplyError::InternalError("EnterSite: hex missing".into()))?;
            for token in &drawn {
                let enemy_id_str = enemy_id_from_token(token);
                let def = mk_data::enemies::get_enemy(&enemy_id_str).ok_or_else(|| {
                    ApplyError::InternalError(format!("EnterSite: unknown enemy {}", enemy_id_str))
                })?;
                hex.enemies.push(HexEnemy {
                    token_id: token.clone(),
                    color: def.color,
                    is_revealed: true,
                });
            }

            enemy_tokens = drawn;
        }

        // Enter combat (ruins: units allowed, no fortification, no night mana rules)
        let entries: Vec<combat::CombatEnemyEntry> = enemy_tokens
            .iter()
            .map(|token| combat::CombatEnemyEntry::map_token(player_pos, token.clone(), false))
            .collect();
        combat::execute_enter_combat_entries(
            state,
            player_idx,
            &entries,
            false,
            Some(player_pos),
            combat::EnterCombatOptions {
                combat_context: CombatContext::AncientRuins,
                ..Default::default()
            },
        )
        .map_err(|e| {
            ApplyError::InternalError(format!("EnterSite: enter_combat failed: {:?}", e))
        })?;

        state.players[player_idx]
            .flags
            .insert(PlayerFlags::HAS_TAKEN_ACTION_THIS_TURN);
        undo_stack.set_checkpoint();

        return Ok(ApplyResult {
            needs_reenumeration: true,
            game_ended: false,
            events: vec![],
        });
    } else if mk_data::sites::draws_fresh_enemies(site_type) {
        if state.scenario_config.forbid_conquered_dungeon_reentry && site.is_conquered {
            return Err(ApplyError::InternalError(
                "EnterSite: conquered dungeon/tomb cannot be re-entered".into(),
            ));
        }

        // Secret Dungeon/Tomb with a pre-drawn face-down token: reveal and fight it
        // instead of drawing an extra enemy.
        if site.is_secret && !hex_state.enemies.is_empty() {
            let hex = state
                .map
                .hexes
                .get_mut(&hex_key)
                .ok_or_else(|| ApplyError::InternalError("EnterSite: hex missing".into()))?;
            for enemy in &mut hex.enemies {
                enemy.is_revealed = true;
            }
            enemy_tokens = hex.enemies.iter().map(|e| e.token_id.clone()).collect();
        } else {
            // Standard Dungeon/Tomb: always draw fresh enemies
            let config = mk_data::sites::adventure_site_enemies(site_type)
                .ok_or_else(|| ApplyError::InternalError("EnterSite: not an adventure site".into()))?;

            let mut drawn = Vec::new();
            for _ in 0..config.count {
                let token = state
                    .enemy_tokens
                    .draw_token(config.color, &mut state.rng)
                    .ok_or_else(|| {
                        ApplyError::InternalError("EnterSite: no enemy tokens available".into())
                    })?;
                drawn.push(token);
            }

            // Place drawn tokens onto hex
            let hex = state.map.hexes.get_mut(&hex_key).ok_or_else(|| ApplyError::InternalError("EnterSite: hex missing".into()))?;
            for token in &drawn {
                let enemy_id_str = enemy_id_from_token(token);
                let def = mk_data::enemies::get_enemy(&enemy_id_str).ok_or_else(|| {
                    ApplyError::InternalError(format!("EnterSite: unknown enemy {}", enemy_id_str))
                })?;
                hex.enemies.push(HexEnemy {
                    token_id: token.clone(),
                    color: def.color,
                    is_revealed: true,
                });
            }

            enemy_tokens = drawn;
        }
    } else if site_type == SiteType::Mine {
        if !state.scenario_config.mines_require_liberation
            || site.is_conquered
            || hex_state.enemies.is_empty()
        {
            return Err(ApplyError::InternalError(
                "EnterSite: mine is not an occupied unliberated mine".into(),
            ));
        }

        let existing: Vec<HexEnemy> = hex_state.enemies.iter().cloned().collect();
        let mut resolved_enemies = ArrayVec::<HexEnemy, MAX_HEX_ENEMIES>::new();
        for mut enemy in existing {
            if enemy.token_id.as_str() == SUBSTITUTE_BROWN_TOKEN_ID {
                if let Some(drawn_token) =
                    state.enemy_tokens.draw_token(EnemyColor::Brown, &mut state.rng)
                {
                    enemy.token_id = drawn_token;
                    enemy.is_revealed = true;
                    resolved_enemies.push(enemy);
                }
            } else {
                enemy.is_revealed = true;
                resolved_enemies.push(enemy);
            }
        }

        if resolved_enemies.is_empty() {
            return Err(ApplyError::InternalError(
                "EnterSite: no mine guardians available to fight".into(),
            ));
        }

        let hex = state
            .map
            .hexes
            .get_mut(&hex_key)
            .ok_or_else(|| ApplyError::InternalError("EnterSite: hex missing".into()))?;
        hex.enemies = resolved_enemies.clone();

        enemy_tokens = resolved_enemies.iter().map(|e| e.token_id.clone()).collect();
    } else {
        // MonsterDen/SpawningGrounds: use existing hex enemies, or draw if none
        if !hex_state.enemies.is_empty() {
            enemy_tokens = hex_state.enemies.iter().map(|e| e.token_id.clone()).collect();
        } else {
            let config = mk_data::sites::adventure_site_enemies(site_type).ok_or_else(|| {
                ApplyError::InternalError("EnterSite: not an adventure site".into())
            })?;

            let mut drawn = Vec::new();
            for _ in 0..config.count {
                let token = state
                    .enemy_tokens
                    .draw_token(config.color, &mut state.rng)
                    .ok_or_else(|| {
                            ApplyError::InternalError(
                                "EnterSite: no enemy tokens available".into(),
                            )
                        })?;
                drawn.push(token);
            }

            // Place drawn tokens onto hex
            let hex = state.map.hexes.get_mut(&hex_key).ok_or_else(|| ApplyError::InternalError("EnterSite: hex missing".into()))?;
            for token in &drawn {
                let enemy_id_str = enemy_id_from_token(token);
                let def = mk_data::enemies::get_enemy(&enemy_id_str).ok_or_else(|| {
                    ApplyError::InternalError(format!("EnterSite: unknown enemy {}", enemy_id_str))
                })?;
                hex.enemies.push(HexEnemy {
                    token_id: token.clone(),
                    color: def.color,
                    is_revealed: true,
                });
            }

            enemy_tokens = drawn;
        }
    }

    // Determine combat options based on site type
    let options = match site_type {
        // Dungeon/Tomb: "Whether you defeat the enemy or not, discard it afterwards"
        SiteType::Dungeon | SiteType::Tomb => combat::EnterCombatOptions {
            units_allowed: false,
            night_mana_rules: true,
            discard_enemies_on_failure: true,
            ..Default::default()
        },
        // Mine (Mine Liberation): Night mana rules apply, units ARE allowed, surviving guardians stay.
        SiteType::Mine => combat::EnterCombatOptions {
            units_allowed: true,
            night_mana_rules: true,
            discard_enemies_on_failure: false,
            ..Default::default()
        },
        _ => Default::default(),
    };

    let is_fortified = mk_data::sites::is_fortified(site_type);

    // Enter combat
    let entries: Vec<combat::CombatEnemyEntry> = enemy_tokens
        .iter()
        .map(|token| combat::CombatEnemyEntry::map_token(player_pos, token.clone(), false))
        .collect();
    combat::execute_enter_combat_entries(
        state,
        player_idx,
        &entries,
        is_fortified,
        Some(player_pos),
        options,
    )
    .map_err(|e| ApplyError::InternalError(format!("EnterSite: enter_combat failed: {:?}", e)))?;

    state.players[player_idx]
        .flags
        .insert(PlayerFlags::HAS_TAKEN_ACTION_THIS_TURN);
    undo_stack.set_checkpoint();

    Ok(ApplyResult {
        needs_reenumeration: true,
        game_ended: false,
        events: Vec::new(),
    })
}

pub(super) fn apply_enter_maze_path(
    state: &mut GameState,
    player_idx: usize,
    path: MazePath,
) -> Result<ApplyResult, ApplyError> {
    let entry = state.players[player_idx]
        .maze_entry
        .clone()
        .ok_or_else(|| ApplyError::InternalError("EnterMazePath: not in Maze entry".into()))?;

    let hex_key = entry.hex_coord.key();
    if state
        .map
        .maze_path_shields
        .get(&hex_key)
        .is_some_and(|m| m.contains_key(&path))
    {
        return Err(ApplyError::InternalError(
            "EnterMazePath: chosen path is already conquered".into(),
        ));
    }

    let cost = path.move_cost();
    let fresh_move = state.players[player_idx]
        .move_points
        .saturating_sub(entry.baseline_move_points);
    if fresh_move < cost {
        return Err(ApplyError::InternalError(format!(
            "EnterMazePath: need {cost} fresh move points, have {fresh_move}"
        )));
    }

    let config = mk_data::sites::adventure_site_enemies(entry.site_type).ok_or_else(|| {
        ApplyError::InternalError("EnterMazePath: site is not a Maze or Labyrinth".into())
    })?;
    let token = state
        .enemy_tokens
        .draw_token(config.color, &mut state.rng)
        .ok_or_else(|| {
            ApplyError::InternalError("EnterMazePath: no enemy tokens available".into())
        })?;
    let enemy_id_str = enemy_id_from_token(&token);
    let def = mk_data::enemies::get_enemy(&enemy_id_str).ok_or_else(|| {
        ApplyError::InternalError(format!("EnterMazePath: unknown enemy {enemy_id_str}"))
    })?;

    {
        let hex = state
            .map
            .hexes
            .get_mut(&hex_key)
            .ok_or_else(|| ApplyError::InternalError("EnterMazePath: hex missing".into()))?;
        hex.enemies.push(HexEnemy {
            token_id: token.clone(),
            color: def.color,
            is_revealed: true,
        });
    }

    state.players[player_idx].move_points -= cost;
    state.players[player_idx].maze_entry = None;

    let entries = [combat::CombatEnemyEntry::map_token(
        entry.hex_coord,
        token,
        false,
    )];
    let chosen = entry.chosen_unit_instance_id;
    combat::execute_enter_combat_entries(
        state,
        player_idx,
        &entries,
        false,
        Some(entry.hex_coord),
        combat::EnterCombatOptions {
            units_allowed: chosen.is_some(),
            allowed_unit_instance_id: chosen,
            maze_path: Some(path),
            night_mana_rules: false,
            discard_enemies_on_failure: true,
            combat_context: CombatContext::MazeOrLabyrinth,
            ..Default::default()
        },
    )
    .map_err(|e| ApplyError::InternalError(format!("EnterMazePath: enter_combat failed: {e:?}")))?;

    Ok(ApplyResult {
        needs_reenumeration: true,
        game_ended: false,
        events: Vec::new(),
    })
}

pub(super) fn apply_abandon_maze_entry(
    state: &mut GameState,
    player_idx: usize,
) -> Result<ApplyResult, ApplyError> {
    if state.players[player_idx].maze_entry.is_none() {
        return Err(ApplyError::InternalError(
            "AbandonMazeEntry: not in Maze entry".into(),
        ));
    }
    state.players[player_idx].maze_entry = None;
    Ok(ApplyResult {
        needs_reenumeration: true,
        game_ended: false,
        events: Vec::new(),
    })
}


pub(super) fn apply_interact_site(
    state: &mut GameState,
    player_idx: usize,
    healing: u32,
) -> Result<ApplyResult, ApplyError> {
    let plan = commerce::validate_interact_site(state, player_idx, healing)
        .map_err(ApplyError::InternalError)?;

    // Apply blanket reputation + shield bonus (once per turn)
    commerce::apply_interaction_bonus_if_needed(state, player_idx);

    let player = &mut state.players[player_idx];
    // Deduct influence
    player.influence_points -= plan.total_cost;

    let healed = crate::effect_queue::remove_wounds_from_hand(player, plan.healing, false);
    crate::effect_queue::apply_golden_grail_draw_on_heal_direct(state, player_idx, healed, None);

    state.players[player_idx]
        .flags
        .insert(PlayerFlags::HAS_TAKEN_ACTION_THIS_TURN);

    Ok(ApplyResult {
        needs_reenumeration: true,
        game_ended: false,
        events: Vec::new(),
    })
}

pub(super) fn apply_heal_unit_at_site(
    state: &mut GameState,
    player_idx: usize,
    unit_instance_id: &UnitInstanceId,
) -> Result<ApplyResult, ApplyError> {
    let plan = commerce::validate_heal_unit_at_site(state, player_idx, unit_instance_id)
        .map_err(ApplyError::InternalError)?;

    // Apply blanket reputation + shield bonus (once per turn)
    commerce::apply_interaction_bonus_if_needed(state, player_idx);

    {
        let player = &mut state.players[player_idx];
        player.healing_points -= plan.pool_used;
        player.influence_points -= plan.influence_cost;
        player.units[plan.unit_idx].heal_one_wound();
        if !player.units_healed_this_turn.contains(unit_instance_id) {
            player.units_healed_this_turn.push(unit_instance_id.clone());
        }
        player.flags.insert(PlayerFlags::HAS_TAKEN_ACTION_THIS_TURN);
    }

    // Hook: Golden Grail basic — fame for healing points spent from card pool
    if plan.pool_used > 0 {
        let fame_bonus = crate::effect_queue::consume_golden_grail_fame(
            &mut state.active_modifiers,
            plan.pool_used,
        );
        if fame_bonus > 0 {
            crate::fame::award_fame(state, player_idx, fame_bonus);
        }
    }

    Ok(ApplyResult {
        needs_reenumeration: true,
        game_ended: false,
        events: Vec::new(),
    })
}

pub(super) fn apply_spend_healing_on_unit(
    state: &mut GameState,
    player_idx: usize,
    unit_instance_id: &UnitInstanceId,
) -> Result<ApplyResult, ApplyError> {
    if state.combat.is_some() {
        return Err(ApplyError::InternalError(
            "SpendHealingOnUnit: cannot heal during combat".into(),
        ));
    }

    let player = &state.players[player_idx];
    let unit_idx = player
        .units
        .iter()
        .position(|u| u.instance_id == *unit_instance_id)
        .ok_or_else(|| ApplyError::InternalError("SpendHealingOnUnit: unit not found".into()))?;

    let unit = &player.units[unit_idx];
    if !unit.wounded {
        return Err(ApplyError::InternalError(
            "SpendHealingOnUnit: unit is not wounded".into(),
        ));
    }

    let needed_hp = unit.level as u32;
    if player.healing_points < needed_hp {
        return Err(ApplyError::InternalError(
            "SpendHealingOnUnit: not enough healing points".into(),
        ));
    }

    {
        let player = &mut state.players[player_idx];
        player.healing_points -= needed_hp;
        player.units[unit_idx].heal_one_wound();
        if !player.units_healed_this_turn.contains(unit_instance_id) {
            player.units_healed_this_turn.push(unit_instance_id.clone());
        }
    }

    // Hook: Golden Grail basic — fame for healing points spent from card pool
    let fame_bonus =
        crate::effect_queue::consume_golden_grail_fame(&mut state.active_modifiers, needed_hp);
    if fame_bonus > 0 {
        crate::fame::award_fame(state, player_idx, fame_bonus);
    }

    Ok(ApplyResult {
        needs_reenumeration: true,
        game_ended: false,
        events: Vec::new(),
    })
}


pub(super) fn apply_plunder_site(
    state: &mut GameState,
    player_idx: usize,
) -> Result<ApplyResult, ApplyError> {
    let player_pos = state.players[player_idx]
        .position
        .ok_or_else(|| ApplyError::InternalError("PlunderSite: no position".into()))?;

    let hex_key = player_pos.key();
    let hex = state
        .map
        .hexes
        .get_mut(&hex_key)
        .ok_or_else(|| ApplyError::InternalError("PlunderSite: hex not found".into()))?;

    if hex.site.is_none() {
        return Err(ApplyError::InternalError("PlunderSite: no site on hex".into()));
    }

    // Village plunder (rulebook): draw 2 cards and −1 reputation only.
    // "Burned" / destroyed is monastery-only (Burn Monastery combat), not plunder.

    // Reputation loss (capped at MIN_REPUTATION)
    let player = &mut state.players[player_idx];
    player.reputation = (player.reputation - 1).max(MIN_REPUTATION);
    player.flags.insert(PlayerFlags::HAS_PLUNDERED_THIS_TURN);

    // Draw 2 cards from deck
    let cards_to_draw = 2.min(player.deck.len());
    for _ in 0..cards_to_draw {
        let card = player.deck.remove(0);
        player.hand.push(card);
    }

    // Clear pending
    state.players[player_idx].pending.active = None;

    Ok(ApplyResult {
        needs_reenumeration: true,
        game_ended: false,
        events: Vec::new(),
    })
}


pub(super) fn apply_decline_plunder(
    state: &mut GameState,
    player_idx: usize,
) -> Result<ApplyResult, ApplyError> {
    // Clear pending
    state.players[player_idx].pending.active = None;

    Ok(ApplyResult {
        needs_reenumeration: true,
        game_ended: false,
        events: Vec::new(),
    })
}


// =============================================================================
// Site commerce handlers
// =============================================================================

pub(super) fn apply_buy_spell(
    state: &mut GameState,
    player_idx: usize,
    card_id: &CardId,
    offer_index: usize,
    mana_color: BasicManaColor,
) -> Result<ApplyResult, ApplyError> {
    let plan = commerce::validate_buy_spell(state, player_idx, card_id, offer_index, mana_color)
        .map_err(ApplyError::InternalError)?;

    // Apply blanket reputation + shield bonus (once per turn)
    commerce::apply_interaction_bonus_if_needed(state, player_idx);

    // Deduct influence
    state.players[player_idx].influence_points -= plan.influence_cost;

    // Consume matching-color mana (token -> usable Source die -> crystal)
    mana::consume_mana_cost(state, player_idx, ManaColor::from(plan.mana_color))
        .ok_or_else(|| ApplyError::InternalError("BuySpell: cannot afford mana cost".into()))?;

    // Insert card at top of deed deck
    state.players[player_idx].deck.insert(0, card_id.clone());

    // Take from spell offer at validated slot (replenishes from deck)
    take_from_offer_at(
        &mut state.offers.spells,
        &mut state.decks.spell_deck,
        plan.offer_index,
    );

    state.players[player_idx]
        .flags
        .insert(PlayerFlags::HAS_TAKEN_ACTION_THIS_TURN);

    Ok(ApplyResult {
        needs_reenumeration: true,
        game_ended: false,
        events: vec![],
    })
}


pub(super) fn apply_learn_advanced_action(
    state: &mut GameState,
    player_idx: usize,
    card_id: &CardId,
    offer_index: usize,
) -> Result<ApplyResult, ApplyError> {
    let plan = commerce::validate_learn_advanced_action(state, player_idx, card_id, offer_index)
        .map_err(ApplyError::InternalError)?;

    // Apply blanket reputation + shield bonus (once per turn)
    commerce::apply_interaction_bonus_if_needed(state, player_idx);

    let player = &mut state.players[player_idx];
    // Deduct influence
    player.influence_points -= plan.influence_cost;

    // Insert card at top of deed deck
    player.deck.insert(0, card_id.clone());

    // Take from monastery offer at validated slot (no replenishment)
    state.offers.monastery_advanced_actions.remove(plan.offer_index);

    state.players[player_idx]
        .flags
        .insert(PlayerFlags::HAS_TAKEN_ACTION_THIS_TURN);

    Ok(ApplyResult {
        needs_reenumeration: true,
        game_ended: false,
        events: vec![],
    })
}


pub(super) fn apply_burn_monastery(
    state: &mut GameState,
    player_idx: usize,
) -> Result<ApplyResult, ApplyError> {
    if crate::pvp::is_sharing_non_exempt_hex(state, player_idx) {
        return Err(ApplyError::InternalError(
            "BurnMonastery: cannot burn monastery while sharing a non-exempt hex".into(),
        ));
    }
    let player_pos = state.players[player_idx]
        .position
        .ok_or_else(|| ApplyError::InternalError("BurnMonastery: no position".into()))?;

    // Deduct reputation (capped at MIN_REPUTATION)
    let player = &mut state.players[player_idx];
    player.reputation = (player.reputation as i32 - BURN_MONASTERY_REP_PENALTY)
        .max(i32::from(MIN_REPUTATION)) as i8;

    // Draw 1 violet enemy token
    let token = state
        .enemy_tokens
        .draw_token(EnemyColor::Violet, &mut state.rng)
        .ok_or_else(|| ApplyError::InternalError("BurnMonastery: no violet tokens".into()))?;

    // Place token onto hex
    let hex_key = player_pos.key();
    let hex = state
        .map
        .hexes
        .get_mut(&hex_key)
        .ok_or_else(|| ApplyError::InternalError("BurnMonastery: hex not found".into()))?;

    let enemy_id_str = enemy_id_from_token(&token);
    let def = mk_data::enemies::get_enemy(&enemy_id_str).ok_or_else(|| {
        ApplyError::InternalError(format!("BurnMonastery: unknown enemy {}", enemy_id_str))
    })?;
    hex.enemies.push(HexEnemy {
        token_id: token.clone(),
        color: def.color,
        is_revealed: true,
    });

    // Interaction is over — player is now in combat, not shopping
    state.players[player_idx]
        .flags
        .remove(PlayerFlags::IS_INTERACTING);

    // Enter combat: units NOT allowed, combat_context = BurnMonastery
    let options = combat::EnterCombatOptions {
        units_allowed: false,
        night_mana_rules: false,
        discard_enemies_on_failure: true,
        combat_context: CombatContext::BurnMonastery,
        ..Default::default()
    };

    let entries = [combat::CombatEnemyEntry::map_token(player_pos, token, false)];
    combat::execute_enter_combat_entries(
        state,
        player_idx,
        &entries,
        false, // not fortified
        Some(player_pos),
        options,
    )
    .map_err(|e| ApplyError::InternalError(format!("BurnMonastery: enter_combat failed: {:?}", e)))?;

    let player = &mut state.players[player_idx];
    player.flags.insert(PlayerFlags::HAS_TAKEN_ACTION_THIS_TURN);
    player.flags.insert(PlayerFlags::HAS_COMBATTED_THIS_TURN);

    Ok(ApplyResult {
        needs_reenumeration: true,
        game_ended: false,
        events: vec![],
    })
}


pub(super) fn apply_altar_tribute(
    state: &mut GameState,
    player_idx: usize,
    mana_sources: &[mk_types::legal_action::ManaSourceInfo],
) -> Result<ApplyResult, ApplyError> {
    if state.combat.is_some() {
        return Err(ApplyError::InternalError(
            "AltarTribute: cannot pay altar tribute during combat".into(),
        ));
    }
    if crate::pvp::is_sharing_non_exempt_hex(state, player_idx) {
        return Err(ApplyError::InternalError(
            "AltarTribute: cannot pay altar tribute while sharing a non-exempt hex".into(),
        ));
    }
    let player = &state.players[player_idx];
    if player.flags.contains(PlayerFlags::IS_RESTING)
        || player.flags.contains(PlayerFlags::HAS_RESTED_THIS_TURN)
    {
        return Err(ApplyError::InternalError(
            "AltarTribute: cannot pay altar tribute while resting".into(),
        ));
    }
    if player
        .flags
        .contains(PlayerFlags::HAS_TAKEN_ACTION_THIS_TURN)
    {
        return Err(ApplyError::InternalError(
            "AltarTribute: already took action this turn".into(),
        ));
    }

    let player_pos = player
        .position
        .ok_or_else(|| ApplyError::InternalError("AltarTribute: no position".into()))?;

    let hex_key = player_pos.key();
    let hex_state = state
        .map
        .hexes
        .get(&hex_key)
        .ok_or_else(|| ApplyError::InternalError("AltarTribute: hex not found".into()))?;
    let site = hex_state
        .site
        .as_ref()
        .ok_or_else(|| ApplyError::InternalError("AltarTribute: no site on hex".into()))?;
    if site.site_type != SiteType::AncientRuins || site.is_conquered {
        return Err(ApplyError::InternalError(
            "AltarTribute: site is not an unconquered Ancient Ruins".into(),
        ));
    }

    let ruins_token = hex_state
        .ruins_token
        .as_ref()
        .ok_or_else(|| ApplyError::InternalError("AltarTribute: no ruins token on hex".into()))?;
    if !ruins_token.is_revealed {
        return Err(ApplyError::InternalError(
            "AltarTribute: ruins token is not revealed".into(),
        ));
    }
    let token_id = ruins_token.token_id.clone();

    // Look up the altar definition
    let altar = match mk_data::ruins_tokens::get_ruins_token(token_id.as_str()) {
        Some(mk_data::ruins_tokens::RuinsTokenDef::Altar(a)) => *a,
        _ => {
            return Err(ApplyError::InternalError(
                "AltarTribute: token is not an altar".into(),
            ));
        }
    };

    let mut costs = Vec::new();
    for &(color, count) in altar.cost {
        for _ in 0..count {
            costs.push(ManaColor::from(color));
        }
    }
    let plan = mana::validate_mana_sources_for_costs(state, player_idx, &costs, mana_sources)
        .map_err(|msg| ApplyError::InternalError(format!("AltarTribute: {msg}")))?;

    mana::consume_mana_payment_plan(state, player_idx, &plan)
        .map_err(|msg| ApplyError::InternalError(format!("AltarTribute: {msg}")))?;

    // Grant fame
    crate::fame::award_fame(state, player_idx, altar.fame);

    // Conquer the site
    if let Some(hex) = state.map.hexes.get_mut(&hex_key) {
        if let Some(ref mut site) = hex.site {
            site.is_conquered = true;
            site.owner = Some(state.players[player_idx].id.clone());
        }
        // Place shield token
        hex.shield_tokens.push(state.players[player_idx].id.clone());
        // Remove ruins token from hex and discard
        hex.ruins_token = None;
    }

    // Discard token to ruins pile
    state.ruins_tokens.discard_token((), &token_id);

    // Set flags
    state.players[player_idx]
        .flags
        .insert(PlayerFlags::HAS_TAKEN_ACTION_THIS_TURN);

    // Check for level-ups from fame gain
    crate::end_turn::process_level_ups_pub(state, player_idx);

    Ok(ApplyResult {
        needs_reenumeration: true,
        game_ended: false,
        events: vec![],
    })
}

pub(super) fn apply_seal_graveyard(
    state: &mut GameState,
    player_idx: usize,
    mana_source: &mk_types::legal_action::ManaSourceInfo,
) -> Result<ApplyResult, ApplyError> {
    if state.combat.is_some() {
        return Err(ApplyError::InternalError(
            "SealGraveyard: cannot seal during combat".into(),
        ));
    }

    let player = &state.players[player_idx];
    if player.flags.intersects(
        PlayerFlags::IS_RESTING | PlayerFlags::HAS_RESTED_THIS_TURN | PlayerFlags::KNOCKED_OUT,
    ) {
        return Err(ApplyError::InternalError(
            "SealGraveyard: cannot seal while resting or knocked out".into(),
        ));
    }

    let pos = player
        .position
        .ok_or_else(|| ApplyError::InternalError("SealGraveyard: no position".into()))?;
    if !crate::pvp::other_players_on_hex(state, player_idx, pos).is_empty() {
        return Err(ApplyError::InternalError(
            "SealGraveyard: cannot seal while another hero shares the hex".into(),
        ));
    }

    let hex_key = pos.key();
    let is_sealable = state
        .map
        .liberation_sites
        .get(&hex_key)
        .is_some_and(|lib| {
            lib.site_type == SiteType::Graveyard
                && lib.is_liberated
                && lib.requires_sealing
                && lib.sealed_by.is_none()
        });
    if !is_sealable {
        return Err(ApplyError::InternalError(
            "SealGraveyard: location is not a liberated unsealed Graveyard".into(),
        ));
    }

    let plan = mana::validate_mana_sources_for_costs(
        state,
        player_idx,
        &[mana_source.color],
        std::slice::from_ref(mana_source),
    )
    .map_err(|msg| ApplyError::InternalError(format!("SealGraveyard: {msg}")))?;

    mana::consume_mana_payment_plan(state, player_idx, &plan)
        .map_err(|msg| ApplyError::InternalError(format!("SealGraveyard: {msg}")))?;

    let player_id = state.players[player_idx].id.clone();
    if let Some(lib) = state.map.liberation_sites.get_mut(&hex_key) {
        lib.sealed_by = Some(player_id.clone());
    }
    if let Some(hex) = state.map.hexes.get_mut(&hex_key) {
        if let Some(ref mut site) = hex.site {
            site.owner = Some(player_id.clone());
        }
        hex.shield_tokens.push(player_id);
    }

    crate::effect_queue::change_reputation(&mut state.players[player_idx], 1);
    crate::faction_scenarios::check_faction_leader_scenario_end(state);

    Ok(ApplyResult {
        needs_reenumeration: true,
        game_ended: false,
        events: vec![],
    })
}

// =============================================================================
// Banner assignment handlers
// =============================================================================

pub(super) fn apply_assign_banner(
    state: &mut GameState,
    player_idx: usize,
    hand_index: usize,
    card_id: &CardId,
    unit_instance_id: &mk_types::ids::UnitInstanceId,
) -> Result<ApplyResult, ApplyError> {
    if state.combat.is_some() {
        return Err(ApplyError::InternalError(
            "AssignBanner: cannot assign banner during combat".into(),
        ));
    }

    let player = &state.players[player_idx];
    if player.flags.contains(PlayerFlags::IS_RESTING) {
        return Err(ApplyError::InternalError(
            "AssignBanner: cannot assign banner while resting".into(),
        ));
    }
    if player.pending.has_active() {
        return Err(ApplyError::InternalError(
            "AssignBanner: cannot assign banner while pending choice is active".into(),
        ));
    }
    if !BANNER_CARD_IDS.contains(&card_id.as_str()) {
        return Err(ApplyError::InternalError(format!(
            "AssignBanner: card '{}' is not a banner",
            card_id.as_str()
        )));
    }
    if hand_index >= player.hand.len() || player.hand[hand_index] != *card_id {
        return Err(ApplyError::InternalError(format!(
            "AssignBanner: hand_index {} invalid or card mismatch",
            hand_index
        )));
    }
    if !crate::unit_eligibility::is_unit_allowed_by_maze_restriction(
        state,
        player_idx,
        unit_instance_id.as_str(),
    ) {
        return Err(ApplyError::InternalError(
            "AssignBanner: unit is not allowed during Maze/Labyrinth action".into(),
        ));
    }
    if !player.units.iter().any(|u| u.instance_id == *unit_instance_id) {
        return Err(ApplyError::InternalError(format!(
            "AssignBanner: unit '{}' not found",
            unit_instance_id.as_str()
        )));
    }
    if player
        .attached_banners
        .iter()
        .any(|b| b.banner_id == *card_id && b.unit_instance_id == *unit_instance_id)
    {
        return Err(ApplyError::InternalError(format!(
            "AssignBanner: banner '{}' is already attached to unit '{}'",
            card_id.as_str(),
            unit_instance_id.as_str()
        )));
    }
    let replaces_existing = player
        .attached_banners
        .iter()
        .any(|b| b.unit_instance_id == *unit_instance_id);
    if !replaces_existing && player.attached_banners.is_full() {
        return Err(ApplyError::InternalError(
            "AssignBanner: attached banner capacity reached".into(),
        ));
    }

    let player = &mut state.players[player_idx];
    // Rulebook 8a: assigning another Banner to the same Unit sends the previous Banner to discard.
    super::units::detach_banners_for_unit(player, unit_instance_id);

    // Move banner directly from hand to attached_banners (kept out of play_area recycling).
    let card = player.hand.remove(hand_index);
    player.attached_banners.push(BannerAttachment {
        banner_id: card,
        unit_instance_id: unit_instance_id.clone(),
        is_used_this_round: false,
    });

    // WHY: Rulebook "Deed Cards" §3c treats assigning a Banner artifact as playing that
    // Deed card from hand for its basic effect (satisfying Rule 5a minimum card play),
    // while keeping HAS_TAKEN_ACTION_THIS_TURN unset because banner assignment is free.
    player
        .flags
        .insert(PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN);
    player.cards_played_this_turn = player.cards_played_this_turn.saturating_add(1);

    Ok(ApplyResult {
        needs_reenumeration: true,
        game_ended: false,
        events: vec![],
    })
}


pub(super) fn apply_use_banner_courage(
    state: &mut GameState,
    player_idx: usize,
    unit_instance_id: &mk_types::ids::UnitInstanceId,
) -> Result<ApplyResult, ApplyError> {
    if !crate::unit_eligibility::is_unit_allowed_by_maze_restriction(
        state,
        player_idx,
        unit_instance_id.as_str(),
    ) {
        return Err(ApplyError::InternalError(
            "UseBannerCourage: unit is not allowed during Maze/Labyrinth action".into(),
        ));
    }
    let player = &mut state.players[player_idx];

    // Find the banner attachment
    let banner_idx = player
        .attached_banners
        .iter()
        .position(|b| {
            b.banner_id.as_str() == CARD_BANNER_OF_COURAGE
                && b.unit_instance_id == *unit_instance_id
                && !b.is_used_this_round
        })
        .ok_or_else(|| {
            ApplyError::InternalError(format!(
                "UseBannerCourage: no unused courage banner on unit '{}'",
                unit_instance_id.as_str()
            ))
        })?;

    // Mark banner as used this round
    player.attached_banners[banner_idx].is_used_this_round = true;

    // Ready the unit
    let unit_idx = player
        .units
        .iter()
        .position(|u| u.instance_id == *unit_instance_id)
        .ok_or_else(|| {
            ApplyError::InternalError(format!(
                "UseBannerCourage: unit '{}' not found",
                unit_instance_id.as_str()
            ))
        })?;

    player.units[unit_idx].state = UnitState::Ready;

    Ok(ApplyResult {
        needs_reenumeration: true,
        game_ended: false,
        events: vec![],
    })
}


pub(super) fn apply_use_banner_fear(
    state: &mut GameState,
    player_idx: usize,
    unit_instance_id: &mk_types::ids::UnitInstanceId,
    enemy_instance_id: &CombatInstanceId,
    attack_index: usize,
) -> Result<ApplyResult, ApplyError> {
    if state.pvp_combat.is_some() {
        let player = &state.players[player_idx];
        let banner_idx = player
            .attached_banners
            .iter()
            .position(|b| {
                b.banner_id.as_str() == CARD_BANNER_OF_FEAR
                    && b.unit_instance_id == *unit_instance_id
                    && !b.is_used_this_round
            })
            .ok_or_else(|| {
                ApplyError::InternalError(format!(
                    "UseBannerFear: no unused fear banner on unit '{}'",
                    unit_instance_id.as_str()
                ))
            })?;
        let unit_idx = player
            .units
            .iter()
            .position(|u| {
                u.instance_id == *unit_instance_id
                    && u.state == UnitState::Ready
                    && !u.wounded
            })
            .ok_or_else(|| {
                ApplyError::InternalError(format!(
                    "UseBannerFear: unit '{}' not ready, wounded, or not found",
                    unit_instance_id.as_str()
                ))
            })?;
        let contributing = crate::pvp::pvp_preventable_contributing_unit_ids(state, player_idx);
        if attack_index != 0 || !contributing.iter().any(|id| id == enemy_instance_id.as_str()) {
            return Err(ApplyError::InternalError(format!(
                "UseBannerFear: unit '{}' is not a preventable PvP contributor",
                enemy_instance_id.as_str()
            )));
        }
        let player = &mut state.players[player_idx];
        player.attached_banners[banner_idx].is_used_this_round = true;
        player.units[unit_idx].state = UnitState::Spent;
        crate::pvp::deduct_pvp_unit_contribution(
            state,
            &mk_types::ids::UnitInstanceId::from(enemy_instance_id.as_str()),
        );
        // Grant +1 fame without triggering mid-PvP level-up pending choices.
        crate::fame::award_fame(state, player_idx, 1);
        return Ok(ApplyResult {
            needs_reenumeration: true,
            game_ended: false,
            events: vec![],
        });
    }

    // Validate banner, unit, and enemy target in full before mutating state.
    if let Some(ref combat) = state.combat {
        if !crate::combat_resolution::is_unit_allowed_in_combat(
            combat,
            &state.players[player_idx],
            unit_instance_id.as_str(),
        ) {
            return Err(ApplyError::InternalError(
                "UseBannerFear: unit is not allowed in this combat".into(),
            ));
        }
    }
    let (banner_idx, unit_idx) = {
        let player = &state.players[player_idx];
        let banner_idx = player
            .attached_banners
            .iter()
            .position(|b| {
                b.banner_id.as_str() == CARD_BANNER_OF_FEAR
                    && b.unit_instance_id == *unit_instance_id
                    && !b.is_used_this_round
            })
            .ok_or_else(|| {
                ApplyError::InternalError(format!(
                    "UseBannerFear: no unused fear banner on unit '{}'",
                    unit_instance_id.as_str()
                ))
            })?;
        let unit_idx = player
            .units
            .iter()
            .position(|u| {
                u.instance_id == *unit_instance_id
                    && u.state == UnitState::Ready
                    && !u.wounded
            })
            .ok_or_else(|| {
                ApplyError::InternalError(format!(
                    "UseBannerFear: unit '{}' not ready, wounded, or not found",
                    unit_instance_id.as_str()
                ))
            })?;
        (banner_idx, unit_idx)
    };

    let enemy_idx = {
        let player_id = &state.players[player_idx].id;
        let combat = state
            .combat
            .as_ref()
            .ok_or_else(|| ApplyError::InternalError("UseBannerFear: no combat".into()))?;
        let (idx, enemy) = combat
            .enemies
            .iter()
            .enumerate()
            .find(|(_, e)| e.instance_id == *enemy_instance_id)
            .ok_or_else(|| {
                ApplyError::InternalError(format!(
                    "UseBannerFear: enemy '{}' not found",
                    enemy_instance_id.as_str()
                ))
            })?;
        if !crate::combat_resolution::player_faces_enemy(
            combat,
            player_id.as_str(),
            enemy,
        ) {
            return Err(ApplyError::InternalError(format!(
                "UseBannerFear: enemy '{}' is not assigned to player",
                enemy_instance_id.as_str()
            )));
        }
        if !crate::combat_resolution::is_targetable_by_player_effects(enemy)
            || crate::combat_resolution::enemy_definition(enemy)
                .is_some_and(|d| d.abilities.contains(&EnemyAbilityType::ArcaneImmunity))
        {
            return Err(ApplyError::InternalError(format!(
                "UseBannerFear: enemy '{}' is immune",
                enemy_instance_id.as_str()
            )));
        }
        if combat.phase != CombatPhase::Block {
            return Err(ApplyError::InternalError(
                "UseBannerFear: only allowed during Block phase".into(),
            ));
        }
        if !crate::combat_resolution::can_attack_player(
            combat,
            enemy,
            player_id,
            &state.active_modifiers,
        ) {
            return Err(ApplyError::InternalError(format!(
                "UseBannerFear: enemy '{}' cannot attack player",
                enemy_instance_id.as_str()
            )));
        }
        let num_attacks = crate::combat_resolution::enemy_definition(enemy)
            .map(mk_data::enemies::attack_count)
            .unwrap_or(0);
        if attack_index >= num_attacks
            || attack_index >= enemy.attacks_cancelled.len()
            || crate::combat_resolution::attack_is_prevented(enemy, attack_index)
        {
            return Err(ApplyError::InternalError(format!(
                "UseBannerFear: attack {} on enemy '{}' is not cancellable",
                attack_index,
                enemy_instance_id.as_str()
            )));
        }
        idx
    };

    // Mark banner as used this round and spend the unit
    let player = &mut state.players[player_idx];
    player.attached_banners[banner_idx].is_used_this_round = true;
    player.units[unit_idx].state = UnitState::Spent;

    // Cancel the enemy attack
    let combat = state.combat.as_mut().ok_or_else(|| {
        ApplyError::InternalError("UseBannerFear: no combat".into())
    })?;
    let enemy = &mut combat.enemies[enemy_idx];

    if attack_index < enemy.attacks_cancelled.len() {
        enemy.attacks_cancelled[attack_index] = true;
    }

    // Grant +1 fame
    crate::fame::award_fame(state, player_idx, 1);
    crate::end_turn::process_level_ups_pub(state, player_idx);

    crate::skills::skills_complex::mark_dueling_unit_involvement(
        state,
        player_idx,
        Some(enemy_instance_id.as_str()),
    );

    Ok(ApplyResult {
        needs_reenumeration: true,
        game_ended: false,
        events: vec![],
    })
}


/// Check if a unit's wound can be negated by Banner of Fortitude on `player`.
/// Returns true if the wound was negated (banner consumed).
pub(crate) fn try_negate_wound_with_fortitude_for_player(
    player: &mut PlayerState,
    unit_instance_id: &mk_types::ids::UnitInstanceId,
) -> bool {
    if let Some(attachment) = player.attached_banners.iter_mut().find(|b| {
        crate::combat_resolution::is_ready_banner_of_fortitude(b, unit_instance_id)
    }) {
        attachment.is_used_this_round = true;
        return true; // wound negated
    }
    false
}

/// Check if a unit's wound can be negated by Banner of Fortitude.
/// Returns true if the wound was negated (banner consumed).
pub fn try_negate_wound_with_fortitude(
    state: &mut GameState,
    player_idx: usize,
    unit_instance_id: &mk_types::ids::UnitInstanceId,
) -> bool {
    try_negate_wound_with_fortitude_for_player(&mut state.players[player_idx], unit_instance_id)
}


// =============================================================================
// City commerce handlers
// =============================================================================

pub(super) fn apply_buy_artifact(
    state: &mut GameState,
    player_idx: usize,
) -> Result<ApplyResult, ApplyError> {
    let cost = commerce::validate_buy_artifact(state, player_idx)
        .map_err(ApplyError::InternalError)?;

    // Apply blanket reputation + shield bonus (once per turn)
    commerce::apply_interaction_bonus_if_needed(state, player_idx);

    // Deduct influence
    state.players[player_idx].influence_points -= cost;

    // Draw up to 2 from artifact deck
    let first = state.decks.artifact_deck.remove(0);
    if state.decks.artifact_deck.is_empty() {
        // Only 1 card in deck: auto-grant (no choice)
        state.players[player_idx].deck.insert(0, first);
    } else {
        // Draw second card, create pending selection
        let second = state.decks.artifact_deck.remove(0);
        let mut choices = ArrayVec::new();
        choices.push(first);
        choices.push(second);
        state.players[player_idx].pending.active =
            Some(mk_types::pending::ActivePending::ArtifactSelection(
                mk_types::pending::PendingArtifactSelection { choices, keep_count: 1 },
            ));
    }

    state.players[player_idx]
        .flags
        .insert(PlayerFlags::HAS_TAKEN_ACTION_THIS_TURN);

    Ok(ApplyResult {
        needs_reenumeration: true,
        game_ended: false,
        events: vec![],
    })
}


pub(super) fn apply_buy_city_advanced_action(
    state: &mut GameState,
    player_idx: usize,
    card_id: &CardId,
    offer_index: usize,
) -> Result<ApplyResult, ApplyError> {
    let plan = commerce::validate_buy_city_advanced_action(state, player_idx, card_id, offer_index)
        .map_err(ApplyError::InternalError)?;

    // Apply blanket reputation + shield bonus (once per turn)
    commerce::apply_interaction_bonus_if_needed(state, player_idx);

    let player = &mut state.players[player_idx];
    // Deduct influence
    player.influence_points -= plan.influence_cost;

    // Insert card at top of deed deck
    player.deck.insert(0, card_id.clone());

    // Take from main AA offer at validated slot (replenishes from deck)
    take_from_offer_at(
        &mut state.offers.advanced_actions,
        &mut state.decks.advanced_action_deck,
        plan.offer_index,
    );

    state.players[player_idx]
        .flags
        .insert(PlayerFlags::HAS_TAKEN_ACTION_THIS_TURN);

    Ok(ApplyResult {
        needs_reenumeration: true,
        game_ended: false,
        events: vec![],
    })
}


pub(super) fn apply_buy_city_aa_from_deck(
    state: &mut GameState,
    player_idx: usize,
) -> Result<ApplyResult, ApplyError> {
    let cost = commerce::validate_buy_city_aa_from_deck(state, player_idx)
        .map_err(ApplyError::InternalError)?;

    // Apply blanket reputation + shield bonus (once per turn)
    commerce::apply_interaction_bonus_if_needed(state, player_idx);

    // Deduct influence
    state.players[player_idx].influence_points -= cost;

    // Pop top card from AA deck (blind draw)
    let card = state.decks.advanced_action_deck.remove(0);

    // Insert at top of deed deck
    state.players[player_idx].deck.insert(0, card);

    state.players[player_idx]
        .flags
        .insert(PlayerFlags::HAS_TAKEN_ACTION_THIS_TURN);

    Ok(ApplyResult {
        needs_reenumeration: true,
        game_ended: false,
        events: vec![],
    })
}


pub(super) fn apply_add_elite_to_offer(
    state: &mut GameState,
    player_idx: usize,
) -> Result<ApplyResult, ApplyError> {
    let cost = commerce::validate_add_elite_to_offer(state, player_idx)
        .map_err(ApplyError::InternalError)?;

    // Apply blanket reputation + shield bonus (once per turn)
    commerce::apply_interaction_bonus_if_needed(state, player_idx);

    // Deduct influence
    state.players[player_idx].influence_points -= cost;

    // Draw from top of elite unit deck (index 0) and add to unit offer
    if !state.decks.elite_unit_deck.is_empty() {
        let unit_id = state.decks.elite_unit_deck.remove(0);
        crate::volkare::push_unit_offer(state, unit_id);
    }

    // Free action — does NOT set HAS_TAKEN_ACTION_THIS_TURN

    Ok(ApplyResult {
        needs_reenumeration: true,
        game_ended: false,
        events: vec![],
    })
}

/// Pay 1 Influence to add the top regular (silver) unit from `unit_deck` to the offer
/// while interacting at or adjacent to a conquered Volkare's Camp (#499).
pub(super) fn apply_add_regular_unit_to_offer(
    state: &mut GameState,
    player_idx: usize,
) -> Result<ApplyResult, ApplyError> {
    let cost = commerce::validate_add_regular_unit_to_offer(state, player_idx)
        .map_err(ApplyError::InternalError)?;

    // Apply blanket reputation + shield bonus (once per turn)
    commerce::apply_interaction_bonus_if_needed(state, player_idx);

    state.players[player_idx].influence_points -= cost;
    let unit_id = state.decks.unit_deck.remove(0);
    crate::volkare::push_unit_offer(state, unit_id);

    // Free action — does NOT set HAS_TAKEN_ACTION_THIS_TURN
    Ok(ApplyResult {
        needs_reenumeration: true,
        game_ended: false,
        events: Vec::new(),
    })
}

/// Initiate Hunting Stragglers combat at or adjacent to a conquered Volkare's Camp (#499).
pub(super) fn apply_pursue_stragglers(
    state: &mut GameState,
    player_idx: usize,
    target: PursuitTarget,
) -> Result<ApplyResult, ApplyError> {
    if state.combat.is_some() {
        return Err(ApplyError::InternalError(
            "PursueStragglers: already in combat".into(),
        ));
    }
    if crate::pvp::is_sharing_non_exempt_hex(state, player_idx) {
        return Err(ApplyError::InternalError(
            "PursueStragglers: cannot pursue while sharing a non-exempt hex".into(),
        ));
    }
    let player = &state.players[player_idx];
    if player.flags.intersects(
        PlayerFlags::HAS_TAKEN_ACTION_THIS_TURN
            | PlayerFlags::IS_RESTING
            | PlayerFlags::HAS_RESTED_THIS_TURN
            | PlayerFlags::KNOCKED_OUT,
    ) {
        return Err(ApplyError::InternalError(
            "PursueStragglers: cannot pursue in current state".into(),
        ));
    }
    let pos = player
        .position
        .ok_or_else(|| ApplyError::InternalError("PursueStragglers: no position".into()))?;
    let Some(camp) = crate::volkare::conquered_volkare_camp_at_or_adjacent(state, pos) else {
        return Err(ApplyError::InternalError(
            "PursueStragglers: not at or adjacent to a conquered Volkare's Camp".into(),
        ));
    };
    if camp.pursued_hexes.contains_key(&pos.key()) {
        return Err(ApplyError::InternalError(
            "PursueStragglers: hex has already been pursued".into(),
        ));
    }

    let colors = crate::legal_actions::sites::pursuit_target_colors(target);
    if !colors
        .iter()
        .all(|&color| crate::legal_actions::sites::pile_has_tokens(state, color, 1))
    {
        return Err(ApplyError::InternalError(
            "PursueStragglers: insufficient enemy tokens in pile".into(),
        ));
    }

    let mut entries = Vec::with_capacity(colors.len());
    for &color in colors {
        let token_id = state
            .enemy_tokens
            .draw_token(color, &mut state.rng)
            .ok_or_else(|| {
                ApplyError::InternalError(
                    "PursueStragglers: failed to draw enemy token".into(),
                )
            })?;
        entries.push(combat::CombatEnemyEntry::encounter_only(token_id, false));
    }

    state.players[player_idx]
        .flags
        .remove(PlayerFlags::IS_INTERACTING);

    let options = combat::EnterCombatOptions {
        units_allowed: true,
        night_mana_rules: false,
        assault_origin: None,
        combat_context: CombatContext::VolkarePursuit,
        ..Default::default()
    };
    combat::execute_enter_combat_entries(state, player_idx, &entries, false, Some(pos), options)
        .map_err(|e| {
            ApplyError::InternalError(format!("PursueStragglers: enter_combat failed: {e:?}"))
        })?;

    let player = &mut state.players[player_idx];
    player.flags.insert(PlayerFlags::HAS_TAKEN_ACTION_THIS_TURN);
    player.flags.insert(PlayerFlags::HAS_COMBATTED_THIS_TURN);

    Ok(ApplyResult {
        needs_reenumeration: true,
        game_ended: false,
        events: Vec::new(),
    })
}

pub(super) fn apply_select_reward(
    state: &mut GameState,
    player_idx: usize,
    card_id: &CardId,
    unit_id: Option<&mk_types::ids::UnitId>,
) -> Result<ApplyResult, ApplyError> {
    let player = &mut state.players[player_idx];

    // Take the pending SiteRewardChoice
    let pending = player.pending.active.take().ok_or_else(|| {
        ApplyError::InternalError("SelectReward: no active pending".into())
    })?;

    let (reward, _reward_index) = match pending {
        ActivePending::SiteRewardChoice { reward, reward_index } => (reward, reward_index),
        _ => {
            return Err(ApplyError::InternalError(
                "SelectReward: active pending is not SiteRewardChoice".into(),
            ));
        }
    };

    match reward {
        SiteReward::Spell { count } => {
            // Move card to top of deed deck
            state.players[player_idx].deck.insert(0, card_id.clone());
            take_from_offer(
                &mut state.offers.spells,
                &mut state.decks.spell_deck,
                card_id.as_str(),
            );

            // If count > 1, re-queue remainder
            if count > 1 {
                queue_site_reward(state, player_idx, SiteReward::Spell { count: count - 1 });
            }
        }
        SiteReward::AdvancedAction { count } => {
            state.players[player_idx].deck.insert(0, card_id.clone());
            take_from_offer(
                &mut state.offers.advanced_actions,
                &mut state.decks.advanced_action_deck,
                card_id.as_str(),
            );

            if count > 1 {
                queue_site_reward(
                    state,
                    player_idx,
                    SiteReward::AdvancedAction { count: count - 1 },
                );
            }
        }
        SiteReward::Unit => {
            // Take the unit from the offer
            let uid = unit_id.ok_or_else(|| {
                ApplyError::InternalError("SelectReward: Unit reward but no unit_id".into())
            })?;
            let offer_idx = state.offers.units.iter().position(|u| u == uid)
                .ok_or_else(|| ApplyError::InternalError(
                    format!("SelectReward: unit {:?} not in offer", uid),
                ))?;
            crate::volkare::remove_unit_offer_at(state, offer_idx);

            // Create PlayerUnit and add to player
            let instance_id = mk_types::ids::UnitInstanceId::from(
                format!("unit_{}", state.next_instance_counter)
            );
            state.next_instance_counter += 1;
            let new_unit = mk_types::state::PlayerUnit {
                instance_id,
                unit_id: uid.clone(),
                level: mk_data::units::get_unit(uid.as_str()).map(|u| u.level).unwrap_or(1),
                state: UnitState::Ready,
                wounded: false,
                poisoned: false,
                used_resistance_this_combat: false,
                used_ability_indices: Vec::new(),
                mana_token: None,
            };
            let inst_id = new_unit.instance_id.clone();
            state.players[player_idx].units.push(new_unit);
            crate::commerce::maybe_bind_overflow_to_bonds_slot(
                &mut state.players[player_idx],
                inst_id,
            );

            // Unit offer is NOT replenished mid-round (rulebook Gain Effects 3b);
            // it is replenished at the start of the next Round.
        }
        _ => {
            return Err(ApplyError::InternalError(format!(
                "SelectReward: unexpected reward type: {:?}",
                reward
            )));
        }
    }

    // Promote next reward if any
    promote_site_reward(state, player_idx);

    Ok(ApplyResult {
        needs_reenumeration: true,
        game_ended: false,
        events: vec![],
    })
}


// =============================================================================
// Site reward queueing & promotion
// =============================================================================

/// Queue a site reward for the player. Auto-grants immediate rewards when no active
/// pending exists, or defers rewards until the current active pending resolves.
pub(crate) fn queue_site_reward(state: &mut GameState, player_idx: usize, reward: SiteReward) {
    match reward {
        SiteReward::Compound { rewards } => {
            // Flatten compound rewards — process each sub-reward in order
            for sub in rewards {
                queue_site_reward(state, player_idx, sub);
            }
        }
        SiteReward::Fame { amount } => {
            crate::fame::award_fame(state, player_idx, amount);
        }
        SiteReward::CrystalRoll { .. }
        | SiteReward::CrystalChoice { .. }
        | SiteReward::AllBasicCrystals
        | SiteReward::DungeonRoll
        | SiteReward::Artifact { .. }
        | SiteReward::Spell { .. }
        | SiteReward::AdvancedAction { .. }
        | SiteReward::Unit => {
            if state.players[player_idx].pending.active.is_some() {
                push_deferred_reward(&mut state.players[player_idx], reward);
            } else {
                activate_or_resolve_site_reward(state, player_idx, reward);
                if state.players[player_idx].pending.active.is_none() {
                    promote_site_reward(state, player_idx);
                }
            }
        }
    }
}

fn push_deferred_reward(player: &mut PlayerState, reward: SiteReward) {
    let deferred = &mut player.pending.deferred;
    for entry in deferred.iter_mut() {
        if let DeferredPending::Rewards(rewards) = entry {
            rewards.push_back(reward);
            return;
        }
    }
    // One queue per player regardless of how many choices the reward contains.
    deferred.push(DeferredPending::Rewards([reward].into()));
}

fn pop_next_deferred_reward(player: &mut PlayerState) -> Option<SiteReward> {
    let deferred = &mut player.pending.deferred;
    let (index, rewards) = deferred.iter_mut().enumerate().find_map(|(i, entry)| match entry {
        DeferredPending::Rewards(rewards) if !rewards.is_empty() => Some((i, rewards)),
        _ => None,
    })?;
    let reward = rewards.pop_front();
    if rewards.is_empty() {
        deferred.remove(index);
    }
    reward
}

fn activate_or_resolve_site_reward(state: &mut GameState, player_idx: usize, reward: SiteReward) {
    match reward {
        SiteReward::Compound { rewards } => {
            for sub in rewards {
                queue_site_reward(state, player_idx, sub);
            }
        }
        SiteReward::Fame { amount } => {
            crate::fame::award_fame(state, player_idx, amount);
        }
        SiteReward::AllBasicCrystals => {
            grant_all_basic_crystals(state, player_idx);
        }
        SiteReward::CrystalRoll { count } => {
            // Roll 0-5 mapping to R/B/G/W/Gold/Black.
            resolve_crystal_rolls(state, player_idx, count);
        }
        SiteReward::CrystalChoice { count } => {
            if count > 0 {
                state.players[player_idx].pending.active =
                    Some(ActivePending::CrystalChoice { remaining: count });
            }
        }
        SiteReward::DungeonRoll => {
            // Roll a mana die: gold/black → Spell, basic color → Artifact.
            let roll = state.rng.next_int(0, 5) as usize;
            if roll >= 4 {
                activate_or_resolve_site_reward(state, player_idx, SiteReward::Spell { count: 1 });
            } else {
                activate_or_resolve_site_reward(
                    state,
                    player_idx,
                    SiteReward::Artifact { count: 1 },
                );
            }
        }
        SiteReward::Artifact { count } => {
            // Draw count+1 from artifact deck, keep count, return rest to deck bottom.
            let deck_len = state.decks.artifact_deck.len() as u32;
            let draw_count = (count + 1).min(deck_len);
            if draw_count == 0 {
                // Empty deck — no reward
            } else if draw_count <= count {
                // Not enough extra cards for a choice — auto-grant all drawn cards
                for _ in 0..draw_count {
                    let artifact = state.decks.artifact_deck.remove(0);
                    state.players[player_idx].deck.insert(0, artifact);
                }
            } else {
                // Draw draw_count, keep count, return rest to bottom
                let mut choices = ArrayVec::new();
                for _ in 0..draw_count {
                    choices.push(state.decks.artifact_deck.remove(0));
                }
                state.players[player_idx].pending.active = Some(
                    ActivePending::ArtifactSelection(mk_types::pending::PendingArtifactSelection {
                        choices,
                        keep_count: count as usize,
                    }),
                );
            }
        }
        SiteReward::Spell { .. } | SiteReward::AdvancedAction { .. } | SiteReward::Unit => {
            // Auto-skip if corresponding offer is empty so player never deadlocks.
            let empty = match reward {
                SiteReward::Unit => state.offers.units.is_empty(),
                SiteReward::Spell { .. } => state.offers.spells.is_empty(),
                SiteReward::AdvancedAction { .. } => state.offers.advanced_actions.is_empty(),
                _ => false,
            };
            if empty {
                return;
            }
            state.players[player_idx].pending.active = Some(ActivePending::SiteRewardChoice {
                reward,
                reward_index: 0,
            });
        }
    }
}

/// Queue `count` deferred Free Explores (merging with any existing entry) and promote if idle.
pub(super) fn queue_free_explores(state: &mut GameState, player_idx: usize, count: u32) {
    if count == 0 {
        return;
    }
    let deferred = &mut state.players[player_idx].pending.deferred;
    if let Some(DeferredPending::FreeExplores(existing)) = deferred
        .iter_mut()
        .find(|entry| matches!(entry, DeferredPending::FreeExplores(_)))
    {
        *existing = existing.saturating_add(count);
    } else {
        deferred.push(DeferredPending::FreeExplores(count));
    }
    promote_site_reward(state, player_idx);
}

/// Promote deferred site rewards (and then Free Explores) until an active pending is created or none remain.
pub(super) fn promote_site_reward(state: &mut GameState, player_idx: usize) {
    while state.players[player_idx].pending.active.is_none() {
        if let Some(reward) = pop_next_deferred_reward(&mut state.players[player_idx]) {
            activate_or_resolve_site_reward(state, player_idx, reward);
            continue;
        }
        let free_pos = state.players[player_idx]
            .pending
            .deferred
            .iter()
            .position(|entry| matches!(entry, DeferredPending::FreeExplores(_)));
        let Some(pos) = free_pos else {
            break;
        };
        let DeferredPending::FreeExplores(count) = state.players[player_idx].pending.deferred.remove(pos) else {
            unreachable!();
        };
        if count > 0 && !crate::legal_actions::explore::enumerate_free_explore_targets(state).is_empty() {
            state.players[player_idx].pending.active =
                Some(ActivePending::FreeExplore { remaining: count });
        }
    }
}


/// Grant 1 crystal of each basic color (Red, Blue, Green, White), capped at
/// `MAX_CRYSTALS_PER_COLOR` per color with no mana-token overflow or Fame fallback
/// (rulebook End of Turn step 5a).
fn grant_all_basic_crystals(state: &mut GameState, player_idx: usize) {
    let player = &mut state.players[player_idx];
    for color in mk_types::enums::ALL_BASIC_MANA_COLORS {
        if crate::mana::crystal_count(&player.crystals, color)
            < crate::mana::MAX_CRYSTALS_PER_COLOR
        {
            crate::mana::gain_crystal(player, color);
        }
    }
}

/// Roll crystal dice one at a time. Basic color → auto-grant crystal.
/// Gold → create CrystalRollColorChoice pending (player picks).
/// Black → +1 fame.
pub(crate) fn resolve_crystal_rolls(state: &mut GameState, player_idx: usize, count: u32) {
    let colors = [
        BasicManaColor::Red,
        BasicManaColor::Blue,
        BasicManaColor::Green,
        BasicManaColor::White,
    ];
    for i in 0..count {
        let roll = state.rng.next_int(0, 5) as usize;
        if roll < 4 {
            // Basic color → gain crystal of that color
            crate::mana::gain_crystal(&mut state.players[player_idx], colors[roll]);
        } else if roll == 4 {
            // Gold → player chooses color (if any color has room)
            let c = &state.players[player_idx].crystals;
            let max = crate::mana::MAX_CRYSTALS_PER_COLOR;
            if c.red < max || c.blue < max || c.green < max || c.white < max {
                state.players[player_idx].pending.active = Some(
                    ActivePending::CrystalRollColorChoice {
                        remaining_rolls: count - i - 1,
                    }
                );
                return; // Remaining rolls resume after choice
            } else {
                // All colors at max → fame +1 instead
                crate::fame::award_fame(state, player_idx, 1);
            }
        } else {
            // Black → +1 fame
            crate::fame::award_fame(state, player_idx, 1);
        }
    }
}

/// Handle player choosing a crystal color after a gold die roll.
pub(super) fn apply_resolve_crystal_roll_color(
    state: &mut GameState,
    player_idx: usize,
    color: BasicManaColor,
    undo_stack: &mut UndoStack,
) -> Result<ApplyResult, ApplyError> {
    let pending = state.players[player_idx].pending.active.take().ok_or_else(|| {
        ApplyError::InternalError("ResolveCrystalRollColor: no active pending".into())
    })?;

    match pending {
        ActivePending::CrystalRollColorChoice { remaining_rolls } => {
            crate::mana::gain_crystal(&mut state.players[player_idx], color);
            if remaining_rolls > 0 {
                resolve_crystal_rolls(state, player_idx, remaining_rolls);
            }
        }
        ActivePending::CrystalChoice { remaining } => {
            crate::mana::gain_crystal(&mut state.players[player_idx], color);
            if remaining > 1 {
                state.players[player_idx].pending.active = Some(ActivePending::CrystalChoice {
                    remaining: remaining - 1,
                });
            }
        }
        _ => {
            return Err(ApplyError::InternalError(
                "ResolveCrystalRollColor: active pending is not CrystalRollColorChoice or CrystalChoice".into(),
            ));
        }
    }
    promote_site_reward(state, player_idx);

    if state.players[player_idx].pending.active.is_none()
        && state.players[player_idx].end_turn_step != EndTurnStage::Start
    {
        undo_stack.set_checkpoint();
        return super::turn_flow::end_turn_result_to_apply(
            crate::end_turn::end_turn(state, player_idx),
            state,
        );
    }

    Ok(ApplyResult {
        needs_reenumeration: true,
        game_ended: false,
        events: vec![],
    })
}

/// Druid Nights: mark the player's current Magical Glade with their Shield token and end
/// movement for the turn (keeps Actions — including PerformIncantation — legal).
pub(super) fn apply_activate_magical_glade(
    state: &mut GameState,
    player_idx: usize,
    replace_player: Option<&mk_types::ids::PlayerId>,
) -> Result<ApplyResult, ApplyError> {
    if !state.scenario_config.glade_activation_enabled {
        return Err(ApplyError::InternalError(
            "ActivateMagicalGlade: glade activation not enabled".into(),
        ));
    }
    if crate::pvp::is_sharing_non_exempt_hex(state, player_idx) {
        return Err(ApplyError::InternalError(
            "ActivateMagicalGlade: cannot activate while sharing a non-exempt hex".into(),
        ));
    }
    if state.combat.is_some()
        || state.players[player_idx].flags.intersects(
            PlayerFlags::HAS_TAKEN_ACTION_THIS_TURN
                | PlayerFlags::IS_RESTING
                | PlayerFlags::HAS_RESTED_THIS_TURN
                | PlayerFlags::MOVEMENT_ENDED_THIS_TURN
                | PlayerFlags::KNOCKED_OUT,
        )
    {
        return Err(ApplyError::InternalError(
            "ActivateMagicalGlade: cannot activate in current state".into(),
        ));
    }
    let player_id = state.players[player_idx].id.clone();
    let player_pos = state.players[player_idx]
        .position
        .ok_or_else(|| ApplyError::InternalError("ActivateMagicalGlade: no position".into()))?;
    let hex_key = player_pos.key();
    let hex = state
        .map
        .hexes
        .get_mut(&hex_key)
        .ok_or_else(|| ApplyError::InternalError("ActivateMagicalGlade: hex not found".into()))?;
    if !hex
        .site
        .as_ref()
        .is_some_and(|s| s.site_type == SiteType::MagicalGlade)
    {
        return Err(ApplyError::InternalError(
            "ActivateMagicalGlade: player is not on a Magical Glade".into(),
        ));
    }
    if hex.shield_tokens.contains(&player_id) {
        return Err(ApplyError::InternalError(
            "ActivateMagicalGlade: player already marked this glade".into(),
        ));
    }

    let at_limit = state
        .scenario_config
        .glade_token_limit
        .is_some_and(|limit| hex.shield_tokens.len() as u32 >= limit);
    if at_limit {
        let target = replace_player.ok_or_else(|| {
            ApplyError::InternalError(
                "ActivateMagicalGlade: glade is at token limit; replace_player required".into(),
            )
        })?;
        let idx = hex
            .shield_tokens
            .iter()
            .position(|id| id == target && id != &player_id)
            .ok_or_else(|| {
                ApplyError::InternalError(
                    "ActivateMagicalGlade: replace_player token not found on glade".into(),
                )
            })?;
        hex.shield_tokens.remove(idx);
    } else if replace_player.is_some() {
        return Err(ApplyError::InternalError(
            "ActivateMagicalGlade: unexpected replace_player below token limit".into(),
        ));
    }

    hex.shield_tokens.push(player_id);

    let player = &mut state.players[player_idx];
    player.move_points = 0;
    player.flags.insert(PlayerFlags::MOVEMENT_ENDED_THIS_TURN);

    Ok(ApplyResult {
        needs_reenumeration: true,
        game_ended: false,
        events: Vec::new(),
    })
}

/// Druid Nights: spend turn Action during a Night round on a non-inhabited hex to draw
/// Incantation enemies scaled to marked Magical Glades (2x Fame, crystals at turn end).
pub(super) fn apply_perform_incantation(
    state: &mut GameState,
    player_idx: usize,
) -> Result<ApplyResult, ApplyError> {
    if !state.scenario_config.incantation_enabled {
        return Err(ApplyError::InternalError(
            "PerformIncantation: incantation not enabled".into(),
        ));
    }
    if state.time_of_day != TimeOfDay::Night {
        return Err(ApplyError::InternalError(
            "PerformIncantation: only allowed during Night".into(),
        ));
    }
    if crate::pvp::is_sharing_non_exempt_hex(state, player_idx) {
        return Err(ApplyError::InternalError(
            "PerformIncantation: cannot perform incantation while sharing a non-exempt hex".into(),
        ));
    }
    if state.combat.is_some()
        || state.players[player_idx].flags.intersects(
            PlayerFlags::HAS_TAKEN_ACTION_THIS_TURN
                | PlayerFlags::IS_RESTING
                | PlayerFlags::HAS_RESTED_THIS_TURN
                | PlayerFlags::KNOCKED_OUT,
        )
    {
        return Err(ApplyError::InternalError(
            "PerformIncantation: cannot perform in current state".into(),
        ));
    }
    let player_id = state.players[player_idx].id.clone();
    if state.night_incantation_players.contains(&player_id) {
        return Err(ApplyError::InternalError(
            "PerformIncantation: already performed an Incantation this Night".into(),
        ));
    }
    let player_pos = state.players[player_idx]
        .position
        .ok_or_else(|| ApplyError::InternalError("PerformIncantation: no position".into()))?;
    let hex = state
        .map
        .hexes
        .get(&player_pos.key())
        .ok_or_else(|| ApplyError::InternalError("PerformIncantation: hex not found".into()))?;
    if hex
        .site
        .as_ref()
        .is_some_and(|s| mk_data::sites::is_inhabited(s.site_type))
    {
        return Err(ApplyError::InternalError(
            "PerformIncantation: cannot perform on an inhabited space".into(),
        ));
    }

    let marked_glades = crate::legal_actions::sites::count_marked_magical_glades(state, &player_id);
    if marked_glades == 0 {
        return Err(ApplyError::InternalError(
            "PerformIncantation: player has no marked Magical Glades".into(),
        ));
    }

    let draw_colors = crate::legal_actions::sites::incantation_draw_plan(state, marked_glades);
    let mut entries = Vec::with_capacity(draw_colors.len());
    for color in draw_colors {
        if let Some(token_id) = state.enemy_tokens.draw_token(color, &mut state.rng) {
            entries.push(combat::CombatEnemyEntry::incantation(token_id, color));
        }
    }
    if entries.is_empty() {
        return Err(ApplyError::InternalError(
            "PerformIncantation: no enemy tokens available to draw".into(),
        ));
    }

    state.night_incantation_players.insert(player_id);
    state.players[player_idx]
        .flags
        .remove(PlayerFlags::IS_INTERACTING);

    let options = combat::EnterCombatOptions {
        units_allowed: true,
        night_mana_rules: true,
        discard_enemies_on_failure: false,
        combat_context: CombatContext::Incantation,
        fame_multiplier: 2,
        ..Default::default()
    };
    combat::execute_enter_combat_entries(
        state,
        player_idx,
        &entries,
        false,
        Some(player_pos),
        options,
    )
    .map_err(|e| ApplyError::InternalError(format!("PerformIncantation: enter_combat failed: {:?}", e)))?;

    let player = &mut state.players[player_idx];
    player.flags.insert(PlayerFlags::HAS_TAKEN_ACTION_THIS_TURN);
    player.flags.insert(PlayerFlags::HAS_COMBATTED_THIS_TURN);

    Ok(ApplyResult {
        needs_reenumeration: true,
        game_ended: false,
        events: Vec::new(),
    })
}

/// Handle selecting an artifact from an ArtifactSelection pending.
pub(super) fn apply_select_artifact(
    state: &mut GameState,
    player_idx: usize,
    card_id: &CardId,
) -> Result<ApplyResult, ApplyError> {
    let pending = state.players[player_idx].pending.active.take().ok_or_else(|| {
        ApplyError::InternalError("SelectArtifact: no active pending".into())
    })?;

    let selection = match pending {
        ActivePending::ArtifactSelection(s) => s,
        _ => {
            return Err(ApplyError::InternalError(
                "SelectArtifact: active pending is not ArtifactSelection".into(),
            ));
        }
    };

    // Verify the chosen card is in the choices
    if !selection.choices.iter().any(|c| c == card_id) {
        return Err(ApplyError::InternalError(
            format!("SelectArtifact: card {:?} not in choices", card_id),
        ));
    }

    // Keep the selected card — add to top of deed deck
    state.players[player_idx].deck.insert(0, card_id.clone());

    if selection.keep_count > 1 {
        let mut remaining = ArrayVec::new();
        for c in &selection.choices {
            if c != card_id {
                remaining.push(c.clone());
            }
        }
        state.players[player_idx].pending.active = Some(ActivePending::ArtifactSelection(
            mk_types::pending::PendingArtifactSelection {
                choices: remaining,
                keep_count: selection.keep_count - 1,
            },
        ));
    } else {
        // Return unchosen cards to artifact deck bottom
        for c in &selection.choices {
            if c != card_id {
                state.decks.artifact_deck.push(c.clone());
            }
        }

        // Promote next reward if any
        promote_site_reward(state, player_idx);
    }

    Ok(ApplyResult {
        needs_reenumeration: true,
        game_ended: false,
        events: vec![],
    })
}

/// Forfeit a unit reward — skip it entirely.
pub(super) fn apply_forfeit_unit_reward(
    state: &mut GameState,
    player_idx: usize,
) -> Result<ApplyResult, ApplyError> {
    let pending = state.players[player_idx].pending.active.take().ok_or_else(|| {
        ApplyError::InternalError("ForfeitUnitReward: no active pending".into())
    })?;

    match pending {
        ActivePending::SiteRewardChoice { reward: SiteReward::Unit, .. } => {}
        _ => {
            return Err(ApplyError::InternalError(
                "ForfeitUnitReward: active pending is not SiteRewardChoice(Unit)".into(),
            ));
        }
    }

    promote_site_reward(state, player_idx);

    Ok(ApplyResult {
        needs_reenumeration: true,
        game_ended: false,
        events: vec![],
    })
}

/// Disband an existing unit and take the reward unit.
pub(super) fn apply_disband_unit_for_reward(
    state: &mut GameState,
    player_idx: usize,
    unit_instance_id: &mk_types::ids::UnitInstanceId,
    reward_unit_id: &mk_types::ids::UnitId,
) -> Result<ApplyResult, ApplyError> {
    match state.players[player_idx].pending.active.as_ref() {
        Some(ActivePending::SiteRewardChoice { reward: SiteReward::Unit, .. }) => {}
        Some(_) => {
            return Err(ApplyError::InternalError(
                "DisbandUnitForReward: active pending is not SiteRewardChoice(Unit)".into(),
            ));
        }
        None => {
            return Err(ApplyError::InternalError(
                "DisbandUnitForReward: no active pending".into(),
            ));
        }
    }

    if state.players[player_idx]
        .bonds_of_loyalty_unit_instance_id
        .as_ref()
        == Some(unit_instance_id)
    {
        return Err(ApplyError::InternalError(format!(
            "DisbandUnitForReward: Bonds of Loyalty unit {:?} cannot be disbanded",
            unit_instance_id
        )));
    }

    let unit_idx = state.players[player_idx]
        .units
        .iter()
        .position(|u| u.instance_id == *unit_instance_id)
        .ok_or_else(|| {
            ApplyError::InternalError(format!(
                "DisbandUnitForReward: unit {:?} not found",
                unit_instance_id
            ))
        })?;

    let offer_idx = state
        .offers
        .units
        .iter()
        .position(|u| u == reward_unit_id)
        .ok_or_else(|| {
            ApplyError::InternalError(format!(
                "DisbandUnitForReward: unit {:?} not in offer",
                reward_unit_id
            ))
        })?;

    state.players[player_idx].pending.active = None;
    super::units::remove_player_unit(state, player_idx, unit_idx);
    crate::volkare::remove_unit_offer_at(state, offer_idx);

    // Create a PlayerUnit and add to player
    let level = mk_data::units::get_unit(reward_unit_id.as_str()).map(|u| u.level).unwrap_or(1);
    let instance_id = mk_types::ids::UnitInstanceId::from(
        format!("unit_{}", state.next_instance_counter)
    );
    state.next_instance_counter += 1;
    let new_unit = mk_types::state::PlayerUnit {
        instance_id,
        unit_id: reward_unit_id.clone(),
        level,
        state: UnitState::Ready,
        wounded: false,
        poisoned: false,
        used_resistance_this_combat: false,
        used_ability_indices: Vec::new(),
        mana_token: None,
    };
    let inst_id = new_unit.instance_id.clone();
    state.players[player_idx].units.push(new_unit);
    crate::commerce::maybe_bind_overflow_to_bonds_slot(&mut state.players[player_idx], inst_id);

    // Unit offer is NOT replenished mid-round (rulebook Gain Effects 3b);
    // it is replenished at the start of the next Round.

    // Promote next reward
    promote_site_reward(state, player_idx);

    Ok(ApplyResult {
        needs_reenumeration: true,
        game_ended: false,
        events: vec![],
    })
}

pub(super) fn apply_resolve_glade_wound(
    state: &mut GameState,
    player_idx: usize,
    choice: &GladeWoundChoice,
    undo_stack: &mut UndoStack,
) -> Result<ApplyResult, ApplyError> {
    let player = &mut state.players[player_idx];

    match choice {
        GladeWoundChoice::Hand => {
            if let Some(idx) = player.hand.iter().position(|c| c.as_str() == CARD_WOUND) {
                player.hand.remove(idx);
            }
        }
        GladeWoundChoice::Discard => {
            if let Some(idx) = player.discard.iter().position(|c| c.as_str() == CARD_WOUND) {
                player.discard.remove(idx);
            }
        }
        GladeWoundChoice::Skip => {
            // Player chose to skip — no wound removed
        }
    }

    // Clear pending
    player.pending.active = None;

    if state.players[player_idx].end_turn_step != EndTurnStage::Start {
        undo_stack.set_checkpoint();
        return super::turn_flow::end_turn_result_to_apply(
            crate::end_turn::end_turn(state, player_idx),
            state,
        );
    }

    Ok(ApplyResult {
        needs_reenumeration: true,
        game_ended: false,
        events: Vec::new(),
    })
}

