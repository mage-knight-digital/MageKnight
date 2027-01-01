//! Site interaction enumeration — EnterSite, InteractSite, BuySpell, LearnAA, BurnMonastery.

use mk_data::sites::{
    CITY_AA_PURCHASE_COST, CITY_ARTIFACT_PURCHASE_COST, CITY_ELITE_UNIT_COST,
    MONASTERY_AA_PURCHASE_COST, VOLKARE_CAMP_REGULAR_UNIT_COST,
};
use mk_types::enums::{BasicManaColor, MazePath, PursuitTarget, SiteType};
use mk_types::legal_action::LegalAction;
use mk_types::state::{GameState, PlayerFlags};

use crate::{commerce, site_entry};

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
    if conquered_camp.is_some() {
        for target in [PursuitTarget::Green, PursuitTarget::Red, PursuitTarget::Both] {
            if site_entry::validate_pursue_stragglers(state, player_idx, target).is_ok() {
                actions.push(LegalAction::PursueStragglers { target });
            }
        }
    }

    let site = hex_state.site.as_ref();
    if let Some(site) = site {
        if site_entry::plan_enter_site(state, player_idx).is_ok() {
            actions.push(LegalAction::EnterSite);
        }

        // AncientRuins — altar tribute (enemy encounters handled by `plan_enter_site` above).
        // NOTE: AncientRuins are NOT blocked by X-space (rep -7) — they're adventure sites.
        if site.site_type == SiteType::AncientRuins
            && !site.is_conquered
            && !player
                .flags
                .contains(PlayerFlags::HAS_TAKEN_ACTION_THIS_TURN)
        {
            if let Some(ref ruins_token) = hex_state.ruins_token {
                if ruins_token.is_revealed {
                    if let Some(mk_data::ruins_tokens::RuinsTokenDef::Altar(altar)) =
                        mk_data::ruins_tokens::get_ruins_token(ruins_token.token_id.as_str())
                    {
                        let sources = collect_altar_mana_sources(state, player_idx, altar);
                        if !sources.is_empty() {
                            actions.push(LegalAction::AltarTribute {
                                mana_sources: sources,
                            });
                        }
                    }
                }
            }
        }

        // BurnMonastery — combat action at non-burned Monastery (not an inhabited-site
        // interaction, so it does not require BeginInteraction and is not blocked by X-space).
        if site_entry::validate_burn_monastery(state, player_idx).is_ok() {
            actions.push(LegalAction::BurnMonastery);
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
                        && crate::setup::has_available_artifacts(&state.decks)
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

/// Enumerate Druid Nights `PerformIncantation` on any non-inhabited hex (including empty terrain).
pub(super) fn enumerate_incantation_action(
    state: &GameState,
    player_idx: usize,
    actions: &mut Vec<LegalAction>,
) {
    if site_entry::validate_perform_incantation(state, player_idx).is_ok() {
        actions.push(LegalAction::PerformIncantation);
    }
}
