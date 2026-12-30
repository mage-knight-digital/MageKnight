//! Site interaction enumeration — EnterSite, InteractSite, BuySpell, LearnAA, BurnMonastery.

use mk_data::sites::{
    adventure_site_enemies, draws_fresh_enemies, is_adventure_site, CITY_AA_PURCHASE_COST,
    CITY_ARTIFACT_PURCHASE_COST, CITY_ELITE_UNIT_COST, MONASTERY_AA_PURCHASE_COST,
    VOLKARE_CAMP_REGULAR_UNIT_COST,
};
use mk_types::enums::{BasicManaColor, MazePath, PursuitTarget, SiteType};
use mk_types::legal_action::LegalAction;
use mk_types::state::{GameState, PlayerFlags};

use crate::commerce;

#[cfg(test)]
pub(crate) use crate::commerce::compute_effective_influence;

pub(super) fn enumerate_site_actions(
    state: &GameState,
    player_idx: usize,
    actions: &mut Vec<LegalAction>,
) {
    let player = &state.players[player_idx];
    let pos = match player.position {
        Some(p) => p,
        None => return,
    };

    let hex_state = match state.map.hexes.get(&pos.key()) {
        Some(h) => h,
        None => return,
    };

    // Common guards: no combat, not resting, not sharing a non-exempt hex with another player
    if commerce::non_reputation_interaction_block(state, player_idx, false).is_some() {
        return;
    }

    let conquered_camp = crate::volkare::conquered_volkare_camp_at_or_adjacent(state, pos);

    // PursueStragglers — combat action at or adjacent to a conquered Volkare's Camp
    // (NOT blocked by X-space reputation -7; works on Camp, Village, and empty adjacent hexes).
    if let Some(camp) = conquered_camp {
        if !player
            .flags
            .contains(PlayerFlags::HAS_TAKEN_ACTION_THIS_TURN)
            && !camp.pursued_hexes.contains_key(&pos.key())
        {
            for target in [PursuitTarget::Green, PursuitTarget::Red, PursuitTarget::Both] {
                if pursuit_target_colors(target)
                    .iter()
                    .all(|&color| pile_has_tokens(state, color, 1))
                {
                    actions.push(LegalAction::PursueStragglers { target });
                }
            }
        }
    }

    let site = hex_state.site.as_ref();
    if let Some(site) = site {

    if !player.flags.contains(PlayerFlags::HAS_TAKEN_ACTION_THIS_TURN)
        && crate::liberation::can_enter(state, pos)
    {
        actions.push(LegalAction::EnterSite);
    }

    // EnterSite — adventure sites
    if is_adventure_site(site.site_type)
        && !player
            .flags
            .contains(PlayerFlags::HAS_TAKEN_ACTION_THIS_TURN)
    {
        // Dungeon/Tomb can be re-entered when conquered (for fame).
        // Maze/Labyrinth allow entry only if player has no shield here and < 3 paths conquered.
        // MonsterDen/SpawningGrounds cannot be entered when conquered.
        let can_enter = if matches!(site.site_type, SiteType::Maze | SiteType::Labyrinth) {
            let path_shields = state.map.maze_path_shields.get(&pos.key());
            let player_already_has_shield =
                path_shields.is_some_and(|m| m.values().any(|owner| owner == &player.id));
            let open_paths =
                MazePath::ALL.len().saturating_sub(path_shields.map_or(0, |m| m.len()));
            !player_already_has_shield && open_paths > 0
        } else if draws_fresh_enemies(site.site_type) {
            // Dungeon/Tomb: normally always enterable (fresh draw); scenarios may forbid re-entry.
            !(state.scenario_config.forbid_conquered_dungeon_reentry && site.is_conquered)
        } else {
            // MonsterDen/SpawningGrounds: only when not conquered
            !site.is_conquered
        };

        // Must have enemies to draw from piles, or existing hex enemies for MonsterDen/SpawningGrounds/secret sites
        if can_enter {
            if draws_fresh_enemies(site.site_type) {
                // Secret Dungeon/Tomb with a pre-drawn face-down enemy is enterable without drawing.
                if site.is_secret && !hex_state.enemies.is_empty() {
                    actions.push(LegalAction::EnterSite);
                } else if let Some(enemies_config) = adventure_site_enemies(site.site_type) {
                    let has_tokens =
                        pile_has_tokens(state, enemies_config.color, enemies_config.count);
                    if has_tokens {
                        actions.push(LegalAction::EnterSite);
                    }
                }
            } else {
                // MonsterDen/SpawningGrounds: use existing hex enemies, or draw if none
                if !hex_state.enemies.is_empty() {
                    actions.push(LegalAction::EnterSite);
                } else if let Some(enemies_config) = adventure_site_enemies(site.site_type) {
                    let has_tokens =
                        pile_has_tokens(state, enemies_config.color, enemies_config.count);
                    if has_tokens {
                        actions.push(LegalAction::EnterSite);
                    }
                }
            }
        }
    }

    // EnterSite — occupied unconquered Mines (Mine Liberation scenario; uninhabited, so -7 rep does not block)
    if state.scenario_config.mines_require_liberation
        && site.site_type == SiteType::Mine
        && !site.is_conquered
        && !hex_state.enemies.is_empty()
        && !player
            .flags
            .contains(PlayerFlags::HAS_TAKEN_ACTION_THIS_TURN)
    {
        let has_fightable_enemy = hex_state.enemies.iter().any(|e| {
            e.token_id.as_str() != mk_data::enemy_piles::SUBSTITUTE_BROWN_TOKEN_ID
                || pile_has_tokens(state, mk_types::enums::EnemyColor::Brown, 1)
        });
        if has_fightable_enemy {
            actions.push(LegalAction::EnterSite);
        }
    }

    // AncientRuins — altar tribute or enter site (enemy token)
    // NOTE: AncientRuins are NOT blocked by X-space (rep -7) — they're adventure sites.
    if site.site_type == SiteType::AncientRuins
        && !site.is_conquered
        && !player
            .flags
            .contains(PlayerFlags::HAS_TAKEN_ACTION_THIS_TURN)
    {
        if let Some(ref ruins_token) = hex_state.ruins_token {
            if ruins_token.is_revealed {
                match mk_data::ruins_tokens::get_ruins_token(ruins_token.token_id.as_str()) {
                    Some(mk_data::ruins_tokens::RuinsTokenDef::Altar(altar)) => {
                        // Check if the player can afford the altar cost
                        let sources = collect_altar_mana_sources(state, player_idx, altar);
                        if !sources.is_empty() {
                            actions.push(LegalAction::AltarTribute {
                                mana_sources: sources,
                            });
                        }
                    }
                    Some(mk_data::ruins_tokens::RuinsTokenDef::Enemy(enemy_token)) => {
                        // If enemies are already on the hex from a previous retreat,
                        // the player can re-enter to fight them (no fresh draw needed).
                        if !hex_state.enemies.is_empty() {
                            actions.push(LegalAction::EnterSite);
                        } else if piles_have_tokens_for_colors(state, enemy_token.enemy_colors) {
                            // First entry: check if all enemy colors have aggregate tokens available
                            actions.push(LegalAction::EnterSite);
                        }
                    }
                    None => {}
                }
            }
        }
    }

    // BurnMonastery — combat action at non-burned Monastery (not an inhabited-site
    // interaction, so it does not require BeginInteraction and is not blocked by X-space).
    if site.site_type == SiteType::Monastery
        && !site.is_burned
        && !player
            .flags
            .contains(PlayerFlags::HAS_TAKEN_ACTION_THIS_TURN)
        && !player
            .flags
            .contains(PlayerFlags::HAS_COMBATTED_THIS_TURN)
    {
        // Must have violet tokens to draw
        if pile_has_tokens(state, mk_types::enums::EnemyColor::Violet, 1) {
            actions.push(LegalAction::BurnMonastery);
        }
    }

    // Druid Nights: ActivateMagicalGlade — mark a Magical Glade with the player's Shield
    // token and end movement for the turn (keeps Actions including PerformIncantation legal).
    if state.scenario_config.glade_activation_enabled
        && site.site_type == SiteType::MagicalGlade
        && !player.flags.intersects(
            PlayerFlags::HAS_TAKEN_ACTION_THIS_TURN
                | PlayerFlags::MOVEMENT_ENDED_THIS_TURN
                | PlayerFlags::KNOCKED_OUT,
        )
        && !hex_state.shield_tokens.contains(&player.id)
    {
        let at_limit = state
            .scenario_config
            .glade_token_limit
            .is_some_and(|limit| hex_state.shield_tokens.len() as u32 >= limit);
        if at_limit {
            let mut opponents: Vec<_> = hex_state
                .shield_tokens
                .iter()
                .filter(|id| *id != &player.id)
                .cloned()
                .collect();
            opponents.sort();
            opponents.dedup();
            for opp_id in opponents {
                actions.push(LegalAction::ActivateMagicalGlade {
                    replace_player: Some(opp_id),
                });
            }
        } else {
            actions.push(LegalAction::ActivateMagicalGlade {
                replace_player: None,
            });
        }
    }
    } // end if let Some(site) = site

    // Realm of the Dead: SealGraveyard — non-action 1-mana sealing on a liberated,
    // unsealed Graveyard when no other active hero shares the hex. Allowed even
    // at Reputation -7 (X-space) and after taking an action this turn.
    if !player.flags.contains(PlayerFlags::KNOCKED_OUT)
        && state
            .map
            .liberation_sites
            .get(&pos.key())
            .is_some_and(|lib| {
                lib.site_type == SiteType::Graveyard
                    && lib.is_liberated
                    && lib.requires_sealing
                    && lib.sealed_by.is_none()
            })
        && crate::pvp::other_players_on_hex(state, player_idx, pos).is_empty()
    {
        for mana_source in crate::mana::usable_single_mana_sources(state, player_idx) {
            actions.push(LegalAction::SealGraveyard { mana_source });
        }
    }

    if site.is_none() && conquered_camp.is_none() {
        return;
    }

    // === Inhabited site & conquered Camp interactions below — blocked by X-space (rep -7) ===
    if commerce::is_blocked_by_x_space_reputation(state, player_idx) {
        return;
    }

    let is_interacting = player.flags.contains(PlayerFlags::IS_INTERACTING);

    if !is_interacting {
        if commerce::can_begin_interaction_at(state, player, pos, site) {
            actions.push(LegalAction::BeginInteraction);
        }
        return;
    }

    // Compute effective influence once (accounts for reputation bonus + city/camp shield tokens)
    let effective_influence = commerce::compute_effective_influence(state, player_idx);

    // Conquered Volkare's Camp benefit: pay 1 Influence to add 1 regular unit from deck to offer.
    if conquered_camp.is_some()
        && effective_influence >= VOLKARE_CAMP_REGULAR_UNIT_COST
        && !state.decks.unit_deck.is_empty()
    {
        actions.push(LegalAction::AddRegularUnitToOffer);
    }

    let Some(site) = site else {
        return;
    };

    // InteractSite & HealUnitAtSite — healing at inhabited sites (Village: 3 Inf/HP, Monastery: 2 Inf/HP)
    if let Some(cost) = commerce::site_healing_cost_if_accessible(state, &player.id, site) {
        let max_healing = commerce::max_hero_healing_at_site(player, cost, effective_influence);
        for healing in 1..=max_healing {
            actions.push(LegalAction::InteractSite { healing });
        }

        // Unit healing at site: costs unit.level healing points per wound.
        // Combines any accumulated healing_points with site-purchased healing points.
        // When player.healing_points >= unit.level, SpendHealingOnUnit is already
        // enumerated for 0 influence, so only emit HealUnitAtSite when influence is needed.
        for unit in &player.units {
            if !unit.wounded || player.healing_points >= unit.level as u32 {
                continue;
            }
            let (_, influence_cost) = commerce::unit_site_heal_payment(player, unit, cost);
            if effective_influence >= influence_cost {
                actions.push(LegalAction::HealUnitAtSite {
                    unit_instance_id: unit.instance_id.clone(),
                });
            }
        }
    }

    // BuySpell — at conquered Mage Tower (7 influence + matching-color mana)
    if commerce::can_buy_spell_at_mage_tower(state, site, player) {
        commerce::enumerate_spell_purchases(state, player_idx, effective_influence, actions);
    }

    // LearnAdvancedAction — at non-burned Monastery
    if commerce::can_learn_aa_at_monastery(site)
        && effective_influence >= MONASTERY_AA_PURCHASE_COST
    {
        for (idx, card_id) in state.offers.monastery_advanced_actions.iter().enumerate() {
            actions.push(LegalAction::LearnAdvancedAction {
                card_id: card_id.clone(),
                offer_index: idx,
            });
        }
    }

    // City commerce — per-color interactions at conquered cities (both colors for Megapolis)
    let (primary_color, secondary_color) =
        crate::movement::city_colors_at(state, hex_state.coord);
    let colors = if secondary_color == primary_color {
        [primary_color, None]
    } else {
        [primary_color, secondary_color]
    };
    for city_color in colors.into_iter().flatten() {
        if commerce::can_use_city_commerce_at(state, hex_state.coord, site, player, city_color) {
            match city_color {
                // Same as MageTower: BuySpell for each spell in offer, requires 7 influence + matching mana
                BasicManaColor::Blue => {
                    commerce::enumerate_spell_purchases(
                        state,
                        player_idx,
                        effective_influence,
                        actions,
                    );
                }
                BasicManaColor::Green => {
                    // AA from main offer (replenished), cost 6
                    if effective_influence >= CITY_AA_PURCHASE_COST {
                        for (idx, card_id) in state.offers.advanced_actions.iter().enumerate() {
                            actions.push(LegalAction::BuyCityAdvancedAction {
                                card_id: card_id.clone(),
                                offer_index: idx,
                            });
                        }
                    }
                    // Blind draw from AA deck, cost 6
                    if effective_influence >= CITY_AA_PURCHASE_COST
                        && !state.decks.advanced_action_deck.is_empty()
                    {
                        actions.push(LegalAction::BuyCityAdvancedActionFromDeck);
                    }
                }
                // Artifact from deck (draw 2, keep 1), cost 12
                BasicManaColor::Red => {
                    if effective_influence >= CITY_ARTIFACT_PURCHASE_COST
                        && !state.decks.artifact_deck.is_empty()
                    {
                        actions.push(LegalAction::BuyArtifact);
                    }
                }
                // Elite unit add: pay 2 influence to add elite unit from elite deck to offer
                BasicManaColor::White => {
                    if effective_influence >= CITY_ELITE_UNIT_COST
                        && !state.decks.elite_unit_deck.is_empty()
                    {
                        actions.push(LegalAction::AddEliteToOffer);
                    }
                }
            }
        }
    }
}

/// Collect mana sources needed to pay an altar's cost, or return empty if unaffordable.
///
/// Uses the shared mana payment planner (`token -> usable Source die -> crystal`),
/// respecting day/night rules and the shared Source die budget.
fn collect_altar_mana_sources(
    state: &GameState,
    player_idx: usize,
    altar: &mk_data::ruins_tokens::AltarToken,
) -> Vec<mk_types::legal_action::ManaSourceInfo> {
    let mut costs = Vec::new();
    for &(color, count) in altar.cost {
        for _ in 0..count {
            costs.push(mk_types::enums::ManaColor::from(color));
        }
    }
    crate::mana::plan_mana_payment(state, player_idx, &costs)
        .map(|plan| plan.iter().map(crate::mana::ManaPaymentSource::to_source_info).collect())
        .unwrap_or_default()
}

/// Enumerate Maze/Labyrinth path commitments and abandon action while in `player.maze_entry`.
pub(super) fn enumerate_maze_entry_actions(
    state: &GameState,
    player_idx: usize,
    actions: &mut Vec<LegalAction>,
) {
    let player = &state.players[player_idx];
    let Some(ref entry) = player.maze_entry else {
        return;
    };
    let fresh_move = player.move_points.saturating_sub(entry.baseline_move_points);
    let path_shields = state.map.maze_path_shields.get(&entry.hex_coord.key());
    for path in MazePath::ALL {
        let conquered = path_shields.is_some_and(|m| m.contains_key(&path));
        if !conquered && fresh_move >= path.move_cost() {
            actions.push(LegalAction::EnterMazePath { path });
        }
    }
    actions.push(LegalAction::AbandonMazeEntry);
}

/// Count how many Magical Glade hexes currently hold `player_id`'s Shield token.
pub(crate) fn count_marked_magical_glades(
    state: &GameState,
    player_id: &mk_types::ids::PlayerId,
) -> usize {
    state
        .map
        .hexes
        .values()
        .filter(|hex| {
            hex.site
                .as_ref()
                .is_some_and(|s| s.site_type == SiteType::MagicalGlade)
                && hex.shield_tokens.contains(player_id)
        })
        .count()
}

/// Ordered enemy token colors to draw for a Druid Nights Incantation with `marked_glades`.
pub(crate) fn incantation_draw_plan(
    state: &GameState,
    marked_glades: usize,
) -> Vec<mk_types::enums::EnemyColor> {
    use mk_types::enums::{EnemyColor, TimeOfDay};
    let night_number = (1..=state.round)
        .filter(|&r| {
            state
                .scenario_config
                .day_night_sequence
                .time_of_day_for_round(r)
                == TimeOfDay::Night
        })
        .count();
    let mut colors = Vec::new();
    if state.scenario_config.epic_third_night_pair_incantation && night_number >= 3 {
        for _ in 0..marked_glades {
            colors.push(EnemyColor::Brown);
            colors.push(EnemyColor::Red);
        }
    } else if night_number >= 2 {
        colors.resize(marked_glades, EnemyColor::Red);
    } else {
        colors.resize(marked_glades, EnemyColor::Brown);
    }
    colors
}

/// Enumerate Druid Nights `PerformIncantation` on any non-inhabited hex (including empty terrain).
pub(super) fn enumerate_incantation_action(
    state: &GameState,
    player_idx: usize,
    actions: &mut Vec<LegalAction>,
) {
    if !state.scenario_config.incantation_enabled
        || state.time_of_day != mk_types::enums::TimeOfDay::Night
        || state.combat.is_some()
        || crate::pvp::is_sharing_non_exempt_hex(state, player_idx)
    {
        return;
    }
    let player = &state.players[player_idx];
    if player.flags.intersects(
        PlayerFlags::HAS_TAKEN_ACTION_THIS_TURN
            | PlayerFlags::IS_RESTING
            | PlayerFlags::HAS_RESTED_THIS_TURN
            | PlayerFlags::KNOCKED_OUT,
    ) {
        return;
    }
    if state.night_incantation_players.contains(&player.id) {
        return;
    }
    let Some(pos) = player.position else {
        return;
    };
    let Some(hex_state) = state.map.hexes.get(&pos.key()) else {
        return;
    };
    if hex_state
        .site
        .as_ref()
        .is_some_and(|s| mk_data::sites::is_inhabited(s.site_type))
    {
        return;
    }
    let marked_glades = count_marked_magical_glades(state, &player.id);
    if marked_glades == 0 {
        return;
    }
    let has_drawable_token = incantation_draw_plan(state, marked_glades)
        .into_iter()
        .any(|color| pile_has_tokens(state, color, 1));
    if has_drawable_token {
        actions.push(LegalAction::PerformIncantation);
    }
}

/// Enemy token colors drawn for a Hunting Stragglers `PursuitTarget` (#499).
pub(crate) fn pursuit_target_colors(target: PursuitTarget) -> &'static [mk_types::enums::EnemyColor] {
    use mk_types::enums::EnemyColor;
    match target {
        PursuitTarget::Green => &[EnemyColor::Green],
        PursuitTarget::Red => &[EnemyColor::Red],
        PursuitTarget::Both => &[EnemyColor::Green, EnemyColor::Red],
    }
}

/// Check if a color pile has at least `count` tokens available.
pub(crate) fn pile_has_tokens(
    state: &GameState,
    color: mk_types::enums::EnemyColor,
    count: u32,
) -> bool {
    use mk_types::enums::EnemyColor;
    let piles = &state.enemy_tokens;
    let (draw, discard) = match color {
        EnemyColor::Green => (&piles.green_draw, &piles.green_discard),
        EnemyColor::Gray => (&piles.gray_draw, &piles.gray_discard),
        EnemyColor::Brown => (&piles.brown_draw, &piles.brown_discard),
        EnemyColor::Violet => (&piles.violet_draw, &piles.violet_discard),
        EnemyColor::White => (&piles.white_draw, &piles.white_discard),
        EnemyColor::Red => (&piles.red_draw, &piles.red_discard),
    };
    (draw.len() + discard.len()) >= count as usize
}

/// Check if the enemy token piles have enough tokens to satisfy all requested colors,
/// aggregating duplicate color slots (e.g. `[Green, Green, Green]` requires at least 3 Green).
pub(crate) fn piles_have_tokens_for_colors(
    state: &GameState,
    colors: &[mk_types::enums::EnemyColor],
) -> bool {
    mk_types::enums::ALL_ENEMY_COLORS.iter().all(|&color| {
        let required = colors.iter().filter(|&&c| c == color).count() as u32;
        required == 0 || pile_has_tokens(state, color, required)
    })
}
