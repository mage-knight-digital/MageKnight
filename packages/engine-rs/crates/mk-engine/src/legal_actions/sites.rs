//! Site interaction enumeration — EnterSite, InteractSite, BuySpell, LearnAA, BurnMonastery.

use mk_data::sites::{
    adventure_site_enemies, draws_fresh_enemies, is_adventure_site, CITY_AA_PURCHASE_COST,
    CITY_ARTIFACT_PURCHASE_COST, CITY_ELITE_UNIT_COST, MONASTERY_AA_PURCHASE_COST,
};
use mk_types::enums::{BasicManaColor, SiteType};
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

    let site = match hex_state.site.as_ref() {
        Some(s) => s,
        None => return,
    };

    // Common guards: no combat, not resting
    if state.combat.is_some() {
        return;
    }
    if player.flags.contains(PlayerFlags::IS_RESTING)
        || player.flags.contains(PlayerFlags::HAS_RESTED_THIS_TURN)
    {
        return;
    }

    // EnterSite — adventure sites
    if is_adventure_site(site.site_type)
        && !player
            .flags
            .contains(PlayerFlags::HAS_TAKEN_ACTION_THIS_TURN)
    {
        // Dungeon/Tomb can be re-entered when conquered (for fame).
        // MonsterDen/SpawningGrounds cannot be entered when conquered.
        let can_enter = if draws_fresh_enemies(site.site_type) {
            // Dungeon/Tomb: always enterable (draw fresh enemies each time)
            true
        } else {
            // MonsterDen/SpawningGrounds: only when not conquered
            !site.is_conquered
        };

        // Must have enemies to draw from piles, or existing hex enemies for MonsterDen/SpawningGrounds
        if can_enter {
            if draws_fresh_enemies(site.site_type) {
                // Dungeon/Tomb: check if enemy pile has tokens
                if let Some(enemies_config) = adventure_site_enemies(site.site_type) {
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
                        } else {
                            // First entry: check if all enemy colors have tokens available
                            let can_fight = enemy_token.enemy_colors.iter().all(|&color| {
                                pile_has_tokens(state, color, 1)
                            });
                            if can_fight {
                                actions.push(LegalAction::EnterSite);
                            }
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

    // === Inhabited site interactions below — blocked by X-space (rep -7) ===
    if player.reputation == -7 {
        return;
    }

    // Check if the player is at an accessible inhabited site
    let is_interacting = player.flags.contains(PlayerFlags::IS_INTERACTING);

    if !is_interacting {
        if commerce::can_begin_interaction(player, site) {
            actions.push(LegalAction::BeginInteraction);
        }
        return;
    }

    // Compute effective influence once (accounts for reputation bonus + shield tokens)
    let effective_influence = commerce::compute_effective_influence(state, player_idx);

    // InteractSite & HealUnitAtSite — healing at inhabited sites (Village: 3 Inf/HP, Monastery: 2 Inf/HP)
    if let Some(cost) = commerce::site_healing_cost_if_accessible(site) {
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
    if commerce::can_buy_spell_at_mage_tower(site, player) {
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

    // City commerce — per-color interactions at conquered cities
    if let Some(city_color) = site.city_color {
        if commerce::can_use_city_commerce(site, player, city_color) {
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
                // Elite unit add: pay 2 influence to add unit from deck to offer
                BasicManaColor::White => {
                    if effective_influence >= CITY_ELITE_UNIT_COST
                        && !state.decks.unit_deck.is_empty()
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
/// For each (color, count) in the altar cost, we need `count` sources of that color.
/// Sources are: tokens of matching color, gold tokens (wild), crystals of matching color.
fn collect_altar_mana_sources(
    state: &GameState,
    player_idx: usize,
    altar: &mk_data::ruins_tokens::AltarToken,
) -> Vec<mk_types::legal_action::ManaSourceInfo> {
    use mk_types::legal_action::ManaSourceInfo;
    use mk_types::enums::{ManaColor, ManaSourceType};

    let player = &state.players[player_idx];
    let mut sources = Vec::new();

    // Track which tokens and crystals we've already "claimed" for this payment
    let mut used_token_indices: Vec<usize> = Vec::new();
    let mut used_crystals = mk_types::state::Crystals::default();
    let mut _used_gold_tokens: usize = 0;

    for &(color, count) in altar.cost {
        let mana_color = ManaColor::from(color);

        for _ in 0..count {
            // Try matching-color token first
            let token_idx = player.pure_mana.iter().enumerate().find(|(i, t)| {
                t.color == mana_color && !used_token_indices.contains(i)
            });

            if let Some((idx, _)) = token_idx {
                used_token_indices.push(idx);
                sources.push(ManaSourceInfo {
                    source_type: ManaSourceType::Token,
                    color: mana_color,
                    die_id: None,
                });
                continue;
            }

            // Try gold token (wild)
            let gold_idx = player.pure_mana.iter().enumerate().find(|(i, t)| {
                t.color == ManaColor::Gold && !used_token_indices.contains(i)
            });

            if let Some((idx, _)) = gold_idx {
                used_token_indices.push(idx);
                _used_gold_tokens += 1;
                sources.push(ManaSourceInfo {
                    source_type: ManaSourceType::Token,
                    color: ManaColor::Gold,
                    die_id: None,
                });
                continue;
            }

            // Try crystal
            let crystal_count = match color {
                mk_types::enums::BasicManaColor::Red => player.crystals.red - used_crystals.red,
                mk_types::enums::BasicManaColor::Blue => player.crystals.blue - used_crystals.blue,
                mk_types::enums::BasicManaColor::Green => player.crystals.green - used_crystals.green,
                mk_types::enums::BasicManaColor::White => player.crystals.white - used_crystals.white,
            };

            if crystal_count > 0 {
                match color {
                    mk_types::enums::BasicManaColor::Red => used_crystals.red += 1,
                    mk_types::enums::BasicManaColor::Blue => used_crystals.blue += 1,
                    mk_types::enums::BasicManaColor::Green => used_crystals.green += 1,
                    mk_types::enums::BasicManaColor::White => used_crystals.white += 1,
                }
                sources.push(ManaSourceInfo {
                    source_type: ManaSourceType::Crystal,
                    color: mana_color,
                    die_id: None,
                });
                continue;
            }

            // Cannot afford — return empty
            return Vec::new();
        }
    }

    sources
}

/// Check if a color pile has at least `count` tokens available.
fn pile_has_tokens(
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
