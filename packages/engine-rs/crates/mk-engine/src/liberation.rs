//! Guarded locations in Shades of Tezla scenarios.

use mk_data::enemy_piles::draw_enemy_token_for_faction;
use mk_data::pile_helpers::TokenPileStore;
use mk_data::sites::{is_liberatable_site, liberation_reward, LIBERATION_REPUTATION_BONUS};
use mk_types::enums::{CombatContext, EnemyColor, Faction, SiteType};
use mk_types::hex::HexCoord;
use mk_types::pending::SiteReward;
use mk_types::rng::RngState;
use mk_types::state::{
    EnemyTokenPiles, GameState, HexEnemy, LiberationEnemySpawn, LiberationSite, MAX_HEX_ENEMIES,
};

use crate::combat::{self, CombatEnemyEntry, CombatError, EnterCombatOptions};
use crate::movement::get_effective_site_type;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LiberationSetupError {
    HexNotRevealed(HexCoord),
    NoSiteOnHex(HexCoord),
    UnsupportedSiteType(SiteType),
    TooManyGuards(SiteType),
    InvalidReward(SiteType),
    InsufficientEnemyTokens {
        color: EnemyColor,
        faction: Option<Faction>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LiberationConfig {
    pub spawns: Vec<LiberationEnemySpawn>,
    pub spawn_immediately: bool,
    pub reward: Option<SiteReward>,
    pub reputation_bonus: i8,
    pub shield_on_liberate: bool,
    pub requires_sealing: bool,
}

impl LiberationConfig {
    pub fn for_site(site_type: SiteType, spawns: Vec<LiberationEnemySpawn>) -> Self {
        Self {
            spawns,
            spawn_immediately: true,
            reward: liberation_reward(site_type),
            reputation_bonus: LIBERATION_REPUTATION_BONUS,
            shield_on_liberate: true,
            requires_sealing: false,
        }
    }
}

// Stage the whole batch, including reshuffles. A failed draw must not consume
// earlier tokens or advance the RNG, even with overlapping faction filters.
struct GuardDraw {
    piles: EnemyTokenPiles,
    rng: RngState,
    enemies: Vec<HexEnemy>,
}

impl GuardDraw {
    fn prepare(
        state: &GameState,
        spawns: &[LiberationEnemySpawn],
    ) -> Result<Self, LiberationSetupError> {
        let mut piles = state.enemy_tokens.clone();
        let mut rng = state.rng;
        let mut enemies = Vec::new();
        for &LiberationEnemySpawn {
            color,
            faction,
            count,
            is_revealed,
        } in spawns
        {
            for _ in 0..count {
                let token_id = match faction {
                    Some(f) => draw_enemy_token_for_faction(&mut piles, color, f, &mut rng),
                    None => piles.draw_token(color, &mut rng),
                }
                .ok_or(LiberationSetupError::InsufficientEnemyTokens { color, faction })?;
                enemies.push(HexEnemy {
                    token_id,
                    color,
                    is_revealed,
                });
            }
        }
        Ok(Self {
            piles,
            rng,
            enemies,
        })
    }

    fn commit(self, state: &mut GameState, key: &str) {
        state.enemy_tokens = self.piles;
        state.rng = self.rng;
        state
            .map
            .hexes
            .get_mut(key)
            .unwrap()
            .enemies
            .extend(self.enemies);
    }
}

fn valid_reward(reward: &SiteReward) -> bool {
    match reward {
        SiteReward::Artifact { count } => {
            (1..mk_types::pending::MAX_ARTIFACT_CHOICES).contains(&(*count as usize))
        }
        SiteReward::Compound { rewards } => rewards.iter().all(valid_reward),
        _ => true,
    }
}

fn validate_config(
    site_type: SiteType,
    spawns: &[LiberationEnemySpawn],
    reward: Option<&SiteReward>,
    existing: usize,
) -> Result<(), LiberationSetupError> {
    if !is_liberatable_site(site_type) {
        return Err(LiberationSetupError::UnsupportedSiteType(site_type));
    }
    if existing + spawns.iter().map(|s| usize::from(s.count)).sum::<usize>() > MAX_HEX_ENEMIES {
        return Err(LiberationSetupError::TooManyGuards(site_type));
    }
    if reward.is_some_and(|r| !valid_reward(r)) {
        return Err(LiberationSetupError::InvalidReward(site_type));
    }
    Ok(())
}

pub(crate) fn validate_rules(
    rules: &[mk_types::state::LiberationLocationRule],
) -> Result<(), LiberationSetupError> {
    for rule in rules {
        validate_config(
            rule.site_type,
            &rule.spawns,
            rule.reward_override.as_ref().and_then(Option::as_ref),
            0,
        )?;
    }
    Ok(())
}

pub fn mark_location_for_liberation(
    state: &mut GameState,
    coord: HexCoord,
    mut config: LiberationConfig,
) -> Result<(), LiberationSetupError> {
    let key = coord.key();
    let hex = state
        .map
        .hexes
        .get(&key)
        .ok_or(LiberationSetupError::HexNotRevealed(coord))?;
    let site_type = get_effective_site_type(state, coord)
        .filter(|_| hex.site.is_some())
        .ok_or(LiberationSetupError::NoSiteOnHex(coord))?;
    validate_config(
        site_type,
        &config.spawns,
        config.reward.as_ref(),
        hex.enemies.len(),
    )?;
    config.spawns.retain(|spawn| spawn.count > 0);
    if config.spawn_immediately && !config.spawns.is_empty() {
        GuardDraw::prepare(state, &config.spawns)?.commit(state, &key);
        config.spawns.clear();
    }
    // Base setup leaves the Artifact deck empty. Seed it once when a scenario
    // opts in, including dynamic placements, without replacing a supplied deck.
    if !state.decks.artifact_deck_initialized && state.decks.artifact_deck.is_empty() {
        state.decks.artifact_deck = mk_data::cards::ARTIFACT_IDS
            .iter()
            .copied()
            .map(mk_types::ids::CardId::from)
            .collect();
        state.rng.shuffle(&mut state.decks.artifact_deck);
    }
    state.decks.artifact_deck_initialized = true;
    let site = state
        .map
        .hexes
        .get_mut(&key)
        .unwrap()
        .site
        .as_mut()
        .unwrap();
    site.is_conquered = false;
    site.owner = None;
    state.map.liberation_sites.insert(
        key,
        LiberationSite {
            coord,
            site_type,
            is_liberated: false,
            liberated_by: None,
            pending_spawns: config.spawns,
            reward: config.reward,
            reputation_bonus: config.reputation_bonus,
            shield_on_liberate: config.shield_on_liberate,
            requires_sealing: config.requires_sealing,
            sealed_by: None,
        },
    );
    Ok(())
}

pub fn location_requires_liberation(state: &GameState, coord: HexCoord) -> bool {
    state.map.liberation_sites.contains_key(&coord.key())
}

pub fn is_location_unliberated(state: &GameState, coord: HexCoord) -> bool {
    state
        .map
        .liberation_sites
        .get(&coord.key())
        .is_some_and(|site| !site.is_liberated)
}

pub fn is_location_liberated(state: &GameState, coord: HexCoord) -> bool {
    state
        .map
        .liberation_sites
        .get(&coord.key())
        .is_some_and(|site| site.is_liberated)
}

pub fn player_location_unliberated(state: &GameState, player_idx: usize) -> bool {
    state.players[player_idx]
        .position
        .is_some_and(|pos| is_location_unliberated(state, pos))
}

/// Apply the first matching rule once. If a pile is exhausted, keep the
/// location locked and retry the batch on entry when tokens are available.
pub fn apply_liberation_rules_on_coords(state: &mut GameState, coords: &[HexCoord]) {
    for &coord in coords {
        let Some(site_type) = get_effective_site_type(state, coord) else {
            continue;
        };
        if !is_liberatable_site(site_type) || location_requires_liberation(state, coord) {
            continue;
        }
        let Some(rule) = state
            .scenario_config
            .liberation_rules
            .iter()
            .find(|r| r.site_type == site_type)
        else {
            continue;
        };
        let mut config = LiberationConfig::for_site(site_type, rule.spawns.clone());
        config.reward = rule.reward_override.clone().unwrap_or(config.reward);
        config.reputation_bonus = rule
            .reputation_bonus_override
            .unwrap_or(config.reputation_bonus);
        config.shield_on_liberate = rule.shield_on_liberate;
        if let Err(LiberationSetupError::InsufficientEnemyTokens { .. }) =
            mark_location_for_liberation(state, coord, config.clone())
        {
            config.spawn_immediately = false;
            mark_location_for_liberation(state, coord, config).expect("validated liberation site");
        }
    }
}

pub(crate) fn leaders_at(state: &GameState, pos: HexCoord) -> impl Iterator<Item = CombatEnemyEntry> + '_ {
    state
        .faction_leaders
        .values()
        .filter(move |l| !l.defeated && l.position == Some(pos))
        .map(move |l| CombatEnemyEntry::faction_leader(l.faction, l.current_level, Some(pos), true))
}

/// Mark an unliberated location liberated by `player_idx`: ownership, optional Shield,
/// Reputation bonus, `SiteConquered` event, and the configured reward. Shared by
/// single-player liberation combat and cooperative Faction Leader assaults.
pub(crate) fn complete_liberation(state: &mut GameState, player_idx: usize, coord: HexCoord) {
    let key = coord.key();
    let player_id = state.players[player_idx].id.clone();
    let location = state.map.liberation_sites.get_mut(&key).expect("marked location");
    let hex = state.map.hexes.get_mut(&key).expect("revealed location");
    let site = hex.site.as_mut().expect("liberation site");
    location.is_liberated = true;
    location.pending_spawns.clear();
    location.liberated_by = Some(player_id.clone());
    site.is_conquered = true;
    site.owner = if location.shield_on_liberate {
        Some(player_id.clone())
    } else {
        None
    };
    if location.shield_on_liberate {
        hex.shield_tokens.push(player_id.clone());
    }
    crate::effect_queue::change_reputation(
        &mut state.players[player_idx],
        i32::from(location.reputation_bonus),
    );
    state.event_buffer.push(mk_types::events::GameEvent::SiteConquered {
        player_id,
        site_type: location.site_type,
    });
    if let Some(reward) = location.reward.clone() {
        crate::action_pipeline::queue_site_reward(state, player_idx, reward);
    }
}

pub(crate) fn can_enter(state: &GameState, pos: HexCoord) -> bool {
    let key = pos.key();
    let Some(site) = state.map.liberation_sites.get(&key) else {
        return false;
    };
    !site.is_liberated
        && (!state.map.hexes[&key].enemies.is_empty()
            || (!site.pending_spawns.is_empty()
                && GuardDraw::prepare(state, &site.pending_spawns).is_ok())
            || leaders_at(state, pos).next().is_some())
}

pub(crate) fn enter(
    state: &mut GameState,
    player_idx: usize,
    pos: HexCoord,
) -> Result<(), CombatError> {
    let key = pos.key();
    let site = &state.map.liberation_sites[&key];
    let guards = &state.map.hexes[&key].enemies;
    let draw = if guards.is_empty() && !site.pending_spawns.is_empty() {
        // A live leader can still be fought when a full batch is unavailable.
        GuardDraw::prepare(state, &site.pending_spawns).ok()
    } else {
        None
    };
    let entries: Vec<_> = draw
        .as_ref()
        .map_or(guards.as_slice(), |d| d.enemies.as_slice())
        .iter()
        .map(|e| CombatEnemyEntry::map_token(pos, e.token_id.clone(), true))
        .chain(leaders_at(state, pos))
        .collect();
    combat::execute_enter_combat_entries(
        state,
        player_idx,
        &entries,
        false,
        Some(pos),
        EnterCombatOptions {
            night_mana_rules: mk_data::sites::is_dark_magic_site(site.site_type),
            combat_context: CombatContext::LiberateLocation,
            ..Default::default()
        },
    )?;
    if let Some(draw) = draw {
        draw.commit(state, &key);
        state
            .map
            .liberation_sites
            .get_mut(&key)
            .unwrap()
            .pending_spawns
            .clear();
    }
    for enemy in &mut state.map.hexes.get_mut(&key).unwrap().enemies {
        enemy.is_revealed = true;
    }
    Ok(())
}
