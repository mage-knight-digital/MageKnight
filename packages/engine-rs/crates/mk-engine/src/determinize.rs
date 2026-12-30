//! Memoryless hidden-information determinization for tree search.
//!
//! [`determinize_state`] clones a [`GameState`] and resamples every component hidden
//! from `observer_idx` while preserving exact client-visible state (`to_client_state`),
//! legal actions, component conservation, and forward rollout playability.

use std::collections::{BTreeMap, BTreeSet};

use mk_data::enemies::get_enemy;
use mk_data::enemy_piles::{enemy_id_from_token, SUBSTITUTE_BROWN_TOKEN_ID};
use mk_data::pile_helpers::TokenPileStore;
use mk_data::tiles::is_city_tile;
use mk_types::enums::{EnemyColor, Faction, TileId, VolkareCampTileMode, ALL_ENEMY_COLORS};
use mk_types::ids::{CardId, EnemyTokenId, PlayerId, RuinsTokenId};
use mk_types::modifier::ModifierEffect;
use mk_types::rng::RngState;
use mk_types::state::{FactionEnemyPiles, GameState};

/// Resample all information hidden from `observer_idx` using `rng`.
///
/// # Panics
///
/// Panics if `observer_idx >= state.players.len()`.
pub fn determinize_state(
    state: &GameState,
    observer_idx: usize,
    rng: &mut RngState,
) -> GameState {
    assert!(
        observer_idx < state.players.len(),
        "determinize_state: observer_idx {observer_idx} out of bounds for {} players",
        state.players.len()
    );

    let mut det = state.clone();
    let observer_id = det.players[observer_idx].id.clone();

    // 1. Fresh RNG so search never sees true future dice/draws.
    det.rng = RngState::new(rng.next_u32());

    // 2. Observer hidden zones: deck + face-down Sparing Power stash + unowned hero skills.
    determinize_observer(&mut det, observer_idx, rng);

    // 4. Shared card & faction-token decks.
    determinize_shared_decks(&mut det, rng);

    // 5. Map tile deck (preserving scenario city/Volkare-camp layering).
    determinize_tile_deck(&mut det, rng);

    // 6. Unified unrevealed enemy token resampling across map, Volkare army, ghostly attacks, and draw piles.
    determinize_enemy_tokens(&mut det, &observer_id, rng);

    // 7. Unrevealed Ruins tokens + ruins draw pile.
    determinize_ruins_tokens(&mut det, rng);

    // 8. Dummy player deck + recomputed remaining turn schedule.
    determinize_dummy_player(&mut det, rng);

    // 9. General Volkare hidden deed deck & extra hero skills.
    determinize_volkare(&mut det, rng);

    det
}

fn determinize_observer(det: &mut GameState, observer_idx: usize, rng: &mut RngState) {
    let observer = &mut det.players[observer_idx];
    shuffle_deck_and_sparing_power(
        &mut observer.deck,
        &mut observer.tactic_state.sparing_power_stored,
        rng,
    );
    rng.shuffle(&mut observer.remaining_hero_skills);
}

fn shuffle_deck_and_sparing_power(
    deck: &mut Vec<CardId>,
    sparing_power_stored: &mut Vec<CardId>,
    rng: &mut RngState,
) {
    if sparing_power_stored.is_empty() {
        rng.shuffle(deck);
        return;
    }
    let deck_len = deck.len();
    let mut pool = Vec::with_capacity(deck_len + sparing_power_stored.len());
    pool.append(deck);
    pool.append(sparing_power_stored);
    rng.shuffle(&mut pool);
    *sparing_power_stored = pool.split_off(deck_len);
    *deck = pool;
}

fn determinize_shared_decks(det: &mut GameState, rng: &mut RngState) {
    rng.shuffle(&mut det.decks.spell_deck);
    rng.shuffle(&mut det.decks.advanced_action_deck);
    rng.shuffle(&mut det.decks.unit_deck);
    rng.shuffle(&mut det.decks.elite_unit_deck);
    if det.decks.artifact_deck_initialized {
        rng.shuffle(&mut det.decks.artifact_deck);
    }
    rng.shuffle(&mut det.faction_tokens.elementalist_draw);
    rng.shuffle(&mut det.faction_tokens.dark_crusaders_draw);
}

fn determinize_tile_deck(det: &mut GameState, rng: &mut RngState) {
    let config = &det.scenario_config;
    rng.shuffle(&mut det.map.tile_deck.countryside);
    rng.shuffle(&mut det.map.tile_deck.city_colors);

    let core = &mut det.map.tile_deck.core;
    if core.len() <= 1 {
        return;
    }

    // Mirrors `mk_data::tiles::create_tile_deck`: Quest and predefined-pool scenarios
    // shuffle all remaining Core/City tiles together as one flat stack.
    if config.volkare_quest.is_some()
        || !config.predefined_countryside_tiles.is_empty()
        || !config.predefined_core_tiles.is_empty()
    {
        rng.shuffle(core);
        return;
    }

    // WHY: `create_tile_deck` places `CoreVolkare` in the city suffix whenever
    // `volkare_camp_tile.is_city_replacement()` (including Lost Relic where
    // `destroyed_cities` is true), and in the non-city prefix for `RequiredInCoreDeck`.
    let volkare_in_city_suffix = config.volkare_camp_tile.is_city_replacement();
    let is_city_slot =
        |tile: TileId| is_city_tile(tile) || (volkare_in_city_suffix && tile == TileId::CoreVolkare);

    let split_idx = core.iter().position(|&t| is_city_slot(t)).unwrap_or(core.len());
    let (non_city_prefix, city_suffix) = core.split_at_mut(split_idx);
    rng.shuffle(non_city_prefix);

    let fixed_cities = !config.fixed_city_tiles.is_empty()
        && matches!(
            config.volkare_camp_tile,
            VolkareCampTileMode::Excluded | VolkareCampTileMode::RequiredInCoreDeck
        );
    if fixed_cities {
        return;
    }

    if config.volkare_camp_tile == VolkareCampTileMode::CityReplacementFinalChallenge
        && city_suffix.last() == Some(&TileId::CoreVolkare)
    {
        let shuffle_len = city_suffix.len().saturating_sub(1);
        rng.shuffle(&mut city_suffix[..shuffle_len]);
    } else {
        rng.shuffle(city_suffix);
    }
}

/// Deterministic ordering key for `(EnemyColor, Option<Faction>)` buckets.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct EnemyBucketKey {
    color_ord: u8,
    faction: Option<Faction>,
}

impl EnemyBucketKey {
    fn new(color: EnemyColor, faction: Option<Faction>) -> Self {
        let color_ord = match color {
            EnemyColor::Green => 0,
            EnemyColor::Red => 1,
            EnemyColor::Brown => 2,
            EnemyColor::Violet => 3,
            EnemyColor::Gray => 4,
            EnemyColor::White => 5,
        };
        Self { color_ord, faction }
    }
}

#[derive(Debug, Clone)]
enum HiddenEnemySlot {
    MapHex { key: String, enemy_idx: usize },
    VolkareArmy { token_idx: usize },
    GhostlyBrown,
    GhostlyRed,
}

fn token_printed_faction(token_id: &EnemyTokenId) -> Option<Faction> {
    get_enemy(&enemy_id_from_token(token_id)).and_then(|def| def.faction)
}

fn faction_draw_pile_mut(
    piles: &mut FactionEnemyPiles,
    color: EnemyColor,
) -> Option<&mut Vec<EnemyTokenId>> {
    match color {
        EnemyColor::Green => Some(&mut piles.green_draw),
        EnemyColor::Brown => Some(&mut piles.brown_draw),
        EnemyColor::Red => Some(&mut piles.red_draw),
        EnemyColor::Gray | EnemyColor::Violet | EnemyColor::White => None,
    }
}

fn bucket_draw_pile_mut(
    det: &mut GameState,
    color: EnemyColor,
    faction: Option<Faction>,
) -> Option<&mut Vec<EnemyTokenId>> {
    match faction {
        None => Some(det.enemy_tokens.piles_mut(color).0),
        Some(f) => det
            .enemy_tokens
            .faction_piles
            .get_mut(&f)
            .and_then(|fp| faction_draw_pile_mut(fp, color)),
    }
}

fn determinize_enemy_tokens(det: &mut GameState, observer_id: &PlayerId, rng: &mut RngState) {
    let faction_sorted = det.enemy_tokens.is_faction_sorted();

    // Observer-scouted face-down tokens are known to the observer and must stay pinned.
    let observer_pinned: BTreeSet<EnemyTokenId> = det
        .active_modifiers
        .iter()
        .filter(|m| m.created_by_player_id == *observer_id)
        .filter_map(|m| match &m.effect {
            ModifierEffect::ScoutFameBonus { token_id, .. } => Some(token_id.clone()),
            _ => None,
        })
        .collect();

    let mut bucket_slots: BTreeMap<EnemyBucketKey, Vec<(HiddenEnemySlot, EnemyTokenId)>> =
        BTreeMap::new();
    let mut bucket_meta: BTreeMap<EnemyBucketKey, (EnemyColor, Option<Faction>)> = BTreeMap::new();

    // Pre-register every active draw pile bucket so draw piles without hidden board slots
    // still shuffle deterministically in canonical order.
    for color in ALL_ENEMY_COLORS {
        let key = EnemyBucketKey::new(color, None);
        bucket_meta.insert(key, (color, None));
    }
    if faction_sorted {
        for &faction in det.enemy_tokens.faction_piles.keys() {
            for color in [EnemyColor::Green, EnemyColor::Brown, EnemyColor::Red] {
                let key = EnemyBucketKey::new(color, Some(faction));
                bucket_meta.insert(key, (color, Some(faction)));
            }
        }
    }

    let bucket_for = |color: EnemyColor, token_id: &EnemyTokenId| {
        let faction = faction_sorted.then(|| token_printed_faction(token_id)).flatten();
        (EnemyBucketKey::new(color, faction), (color, faction))
    };

    // Collect hidden map hex enemies (skipping sentinel substitute tokens and observer pins).
    for (hex_key, hex) in &det.map.hexes {
        for (enemy_idx, enemy) in hex.enemies.iter().enumerate() {
            if enemy.is_revealed
                || enemy.token_id.as_str() == SUBSTITUTE_BROWN_TOKEN_ID
                || observer_pinned.contains(&enemy.token_id)
            {
                continue;
            }
            let (bkey, meta) = bucket_for(enemy.color, &enemy.token_id);
            bucket_meta.entry(bkey).or_insert(meta);
            bucket_slots
                .entry(bkey)
                .or_default()
                .push((
                    HiddenEnemySlot::MapHex {
                        key: hex_key.clone(),
                        enemy_idx,
                    },
                    enemy.token_id.clone(),
                ));
        }
    }

    // Collect hidden Volkare army tokens.
    if let Some(army) = det.volkare.as_ref().and_then(|v| v.army.as_ref()) {
        for (token_idx, enemy) in army.tokens.iter().enumerate() {
            if enemy.is_revealed || observer_pinned.contains(&enemy.token_id) {
                continue;
            }
            let (bkey, meta) = bucket_for(enemy.color, &enemy.token_id);
            bucket_meta.entry(bkey).or_insert(meta);
            bucket_slots
                .entry(bkey)
                .or_default()
                .push((HiddenEnemySlot::VolkareArmy { token_idx }, enemy.token_id.clone()));
        }
    }

    // Collect face-down Ghostly Attacks tokens.
    if let Some(ref ga) = det.ghostly_attacks {
        if let Some(ref tid) = ga.brown_token {
            if !observer_pinned.contains(tid) {
                let (bkey, meta) = bucket_for(EnemyColor::Brown, tid);
                bucket_meta.entry(bkey).or_insert(meta);
                bucket_slots
                    .entry(bkey)
                    .or_default()
                    .push((HiddenEnemySlot::GhostlyBrown, tid.clone()));
            }
        }
        if let Some(ref tid) = ga.red_token {
            if !observer_pinned.contains(tid) {
                let (bkey, meta) = bucket_for(EnemyColor::Red, tid);
                bucket_meta.entry(bkey).or_insert(meta);
                bucket_slots
                    .entry(bkey)
                    .or_default()
                    .push((HiddenEnemySlot::GhostlyRed, tid.clone()));
            }
        }
    }

    // Shuffle each bucket's hidden slots together with its matching draw pile and record
    // slot replacements so hidden internal references stay aligned.
    let mut old_to_new: BTreeMap<EnemyTokenId, EnemyTokenId> = BTreeMap::new();

    for (bkey, (color, faction)) in bucket_meta {
        let slots = bucket_slots.remove(&bkey).unwrap_or_default();
        let draw_start = bucket_draw_pile_mut(det, color, faction)
            .map(|draw| usize::from(draw.first().is_some_and(|t| observer_pinned.contains(t))))
            .unwrap_or(0);
        let draw_pool_len = bucket_draw_pile_mut(det, color, faction)
            .map(|draw| draw.len().saturating_sub(draw_start))
            .unwrap_or(0);

        let total = slots.len() + draw_pool_len;
        if total <= 1 {
            continue;
        }

        let mut pool = Vec::with_capacity(total);
        for (_, tid) in &slots {
            pool.push(tid.clone());
        }
        let old_draw_top = bucket_draw_pile_mut(det, color, faction).and_then(|draw| {
            let unpinned_top = (draw_start == 0).then(|| draw.first().cloned()).flatten();
            pool.extend(draw.drain(draw_start..));
            unpinned_top
        });

        rng.shuffle(&mut pool);
        let mut iter = pool.into_iter();

        for (slot, old_tid) in slots {
            let new_tid = iter.next().expect("pool length matches slots + draw");
            old_to_new.insert(old_tid, new_tid.clone());
            match slot {
                HiddenEnemySlot::MapHex { key, enemy_idx } => {
                    if let Some(hex) = det.map.hexes.get_mut(&key) {
                        hex.enemies[enemy_idx].token_id = new_tid;
                    }
                }
                HiddenEnemySlot::VolkareArmy { token_idx } => {
                    if let Some(army) = det.volkare.as_mut().and_then(|v| v.army.as_mut()) {
                        army.tokens[token_idx].token_id = new_tid;
                    }
                }
                HiddenEnemySlot::GhostlyBrown => {
                    if let Some(ref mut ga) = det.ghostly_attacks {
                        ga.brown_token = Some(new_tid);
                    }
                }
                HiddenEnemySlot::GhostlyRed => {
                    if let Some(ref mut ga) = det.ghostly_attacks {
                        ga.red_token = Some(new_tid);
                    }
                }
            }
        }

        if let Some(draw) = bucket_draw_pile_mut(det, color, faction) {
            draw.extend(iter);
            if let (Some(old_top), Some(new_top)) = (old_draw_top, draw.first()) {
                old_to_new.insert(old_top, new_top.clone());
            }
        }
    }

    if old_to_new.is_empty() {
        return;
    }

    // Remap opponent-owned ScoutFameBonus modifiers whose peeked hidden slot changed.
    for modifier in &mut det.active_modifiers {
        if modifier.created_by_player_id == *observer_id {
            continue;
        }
        if let ModifierEffect::ScoutFameBonus { token_id, .. } = &mut modifier.effect {
            if let Some(new_tid) = old_to_new.get(token_id) {
                *token_id = new_tid.clone();
            }
        }
    }

    // WHY: PendingVolkareAttack and CooperativeAssault snapshot unrevealed troop/garrison
    // token IDs before combat begins; keep them synchronized with the resampled slots so
    // forward rollouts never fail troop/garrison validation.
    if let Some(ref mut pva) = det.pending_volkare_attack {
        for tid in &mut pva.troop_token_ids {
            if let Some(new_tid) = old_to_new.get(tid) {
                *tid = new_tid.clone();
            }
        }
    }
    if let Some(ref mut coop) = det.cooperative_assault {
        for participant in &mut coop.participants {
            for tid in &mut participant.assigned_garrison_tokens {
                if let Some(new_tid) = old_to_new.get(tid) {
                    *tid = new_tid.clone();
                }
            }
        }
    }
}

fn determinize_ruins_tokens(det: &mut GameState, rng: &mut RngState) {
    let mut hidden_keys: Vec<String> = Vec::new();
    let mut pool: Vec<RuinsTokenId> = Vec::new();

    for (hex_key, hex) in &det.map.hexes {
        if let Some(ref rt) = hex.ruins_token {
            if !rt.is_revealed {
                hidden_keys.push(hex_key.clone());
                pool.push(rt.token_id.clone());
            }
        }
    }

    pool.append(&mut det.ruins_tokens.draw);
    rng.shuffle(&mut pool);

    let mut iter = pool.into_iter();
    for hex_key in hidden_keys {
        if let Some(rt) = det
            .map
            .hexes
            .get_mut(&hex_key)
            .and_then(|h| h.ruins_token.as_mut())
        {
            rt.token_id = iter.next().expect("pool length matches hidden ruins + draw");
        }
    }
    det.ruins_tokens.draw = iter.collect();
}

fn determinize_dummy_player(det: &mut GameState, rng: &mut RngState) {
    let Some(ref mut dummy) = det.dummy_player else {
        return;
    };
    rng.shuffle(&mut dummy.deck);
    let keep = dummy.current_turn_index.min(dummy.precomputed_turns.len());
    dummy.precomputed_turns.truncate(keep);
    let remaining = crate::dummy_player::precompute_dummy_turns(dummy);
    dummy.precomputed_turns.extend(remaining);
}

fn determinize_volkare(det: &mut GameState, rng: &mut RngState) {
    let Some(ref mut volkare) = det.volkare else {
        return;
    };
    rng.shuffle(&mut volkare.deed_deck);
    rng.shuffle(&mut volkare.extra_hero_skills);
}
