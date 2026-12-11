//! Combat entry — `execute_enter_combat()`.
//!
//! Creates a CombatState from enemy token IDs, matching TS `createCombatState()`.

use std::collections::BTreeMap;

use crate::action_result::ApplyError;
use mk_data::enemies::{attack_count, get_enemy};
use mk_data::enemy_piles::enemy_id_from_token;
use mk_types::enums::*;
use mk_types::hex::HexCoord;
use mk_types::ids::*;
use mk_types::state::*;

// =============================================================================
// Error type
// =============================================================================

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CombatError {
    UnknownEnemy(String),
    NoEnemies,
}

// =============================================================================
// Options
// =============================================================================

/// Options for entering combat.
pub struct EnterCombatOptions {
    pub units_allowed: bool,
    pub night_mana_rules: bool,
    pub assault_origin: Option<HexCoord>,
    pub discard_enemies_on_failure: bool,
    pub combat_context: CombatContext,
    pub enemy_assignments: Option<BTreeMap<String, Vec<String>>>,
    pub city_color: Option<BasicManaColor>,
}

impl Default for EnterCombatOptions {
    fn default() -> Self {
        Self {
            units_allowed: true,
            night_mana_rules: false,
            assault_origin: None,
            discard_enemies_on_failure: false,
            combat_context: CombatContext::Standard,
            enemy_assignments: None,
            city_color: None,
        }
    }
}

/// Construct a [`CombatEnemy`] with initialized multi-attack tracking vectors.
pub fn build_combat_enemy(
    instance_id: CombatInstanceId,
    enemy_id: EnemyId,
    num_attacks: usize,
    is_required_for_conquest: bool,
    summoned_by_instance_id: Option<CombatInstanceId>,
    origin: CombatEnemyOrigin,
) -> CombatEnemy {
    CombatEnemy {
        instance_id,
        enemy_id,
        is_blocked: false,
        is_defeated: false,
        damage_assigned: false,
        is_required_for_conquest,
        summoned_by_instance_id,
        is_summoner_hidden: false,
        attacks_blocked: vec![false; num_attacks],
        attacks_damage_assigned: vec![false; num_attacks],
        attacks_cancelled: vec![false; num_attacks],
        origin,
    }
}

/// A single enemy participant entering combat with explicit provenance.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CombatEnemyEntry {
    pub token_id: EnemyTokenId,
    pub origin: CombatEnemyOrigin,
    pub is_required_for_conquest: bool,
}

impl CombatEnemyEntry {
    /// Construct an entry linked to a specific map hex and token ID.
    pub fn map_token(
        hex_coord: HexCoord,
        token_id: EnemyTokenId,
        is_required_for_conquest: bool,
    ) -> Self {
        Self {
            origin: CombatEnemyOrigin::MapToken {
                hex_coord,
                token_id: token_id.clone(),
            },
            token_id,
            is_required_for_conquest,
        }
    }

    /// Construct an encounter-only entry not linked to any map hex.
    pub fn encounter_only(token_id: EnemyTokenId, is_required_for_conquest: bool) -> Self {
        Self {
            token_id,
            origin: CombatEnemyOrigin::EncounterOnly,
            is_required_for_conquest,
        }
    }
}

// =============================================================================
// Enter combat
// =============================================================================

/// Enter combat with explicit per-enemy provenance entries.
///
/// Steps:
/// 1. Look up each entry's enemy definition via `enemy_id_from_token()` + `get_enemy()`
/// 2. Create `CombatEnemy` instances with instance IDs `"enemy_0"`, `"enemy_1"`, etc.
/// 3. Initialize multi-attack tracking vectors and encounter origin
/// 4. Clear player healing points (rulebook: unspent healing disappears)
/// 5. Set `state.combat = Some(Box::new(combat_state))`
pub fn execute_enter_combat_entries(
    state: &mut GameState,
    player_idx: usize,
    entries: &[CombatEnemyEntry],
    is_fortified: bool,
    combat_hex_coord: Option<HexCoord>,
    options: EnterCombatOptions,
) -> Result<(), CombatError> {
    if entries.is_empty() {
        return Err(CombatError::NoEnemies);
    }

    let mut enemies = Vec::with_capacity(entries.len());

    for (i, entry) in entries.iter().enumerate() {
        let enemy_id_str = enemy_id_from_token(&entry.token_id);
        let def = get_enemy(&enemy_id_str)
            .ok_or_else(|| CombatError::UnknownEnemy(enemy_id_str.clone()))?;

        let num_attacks = attack_count(def);

        enemies.push(build_combat_enemy(
            CombatInstanceId::from(format!("enemy_{}", i)),
            EnemyId::from(enemy_id_str),
            num_attacks,
            entry.is_required_for_conquest,
            None,
            entry.origin.clone(),
        ));
    }

    let combat = CombatState {
        phase: CombatPhase::RangedSiege,
        enemies,
        wounds_this_combat: 0,
        wounds_added_to_hand_this_combat: false,
        fame_gained: 0,
        is_at_fortified_site: is_fortified,
        units_allowed: options.units_allowed,
        night_mana_rules: options.night_mana_rules,
        assault_origin: options.assault_origin,
        combat_hex_coord,
        all_damage_blocked_this_phase: false,
        discard_enemies_on_failure: options.discard_enemies_on_failure,
        combat_context: options.combat_context,
        per_enemy_attack: BTreeMap::new(),
        cumbersome_reductions: BTreeMap::new(),
        cumbersome_attack_reductions: BTreeMap::new(),
        used_defend: BTreeMap::new(),
        defend_bonuses: BTreeMap::new(),
        vampiric_armor_bonus: BTreeMap::new(),
        paid_thugs_damage_influence: BTreeMap::new(),
        paid_thugs_damage_influence_by_player: BTreeMap::new(),
        damage_redirects: BTreeMap::new(),
        enemy_assignments: options.enemy_assignments,
        paid_heroes_assault_influence: false,
        declared_attack_targets: None,
        declared_attack_type: None,
        has_paralyze_damage_to_hero: false,
        wounds_to_hand_by_player: BTreeMap::new(),
        ranged_siege_defeats: 0,
        city_color: options.city_color,
        defeat_order: Vec::new(),
    };

    // Clear healing points (rulebook: unspent healing disappears when entering combat)
    state.players[player_idx].healing_points = 0;

    state.combat = Some(Box::new(combat));

    Ok(())
}

/// Enter combat with the given enemy tokens.
///
/// When `combat_hex_coord` is provided and matching tokens exist on that hex,
/// those participants are linked via `CombatEnemyOrigin::MapToken` (1-to-1);
/// otherwise participants are marked `CombatEnemyOrigin::EncounterOnly`.
pub fn execute_enter_combat(
    state: &mut GameState,
    player_idx: usize,
    enemy_token_ids: &[EnemyTokenId],
    is_fortified: bool,
    combat_hex_coord: Option<HexCoord>,
    options: EnterCombatOptions,
) -> Result<(), CombatError> {
    let entries: Vec<CombatEnemyEntry> = if let Some(hex_coord) = combat_hex_coord {
        let hex_enemies = state
            .map
            .hexes
            .get(&hex_coord.key())
            .map(|h| h.enemies.as_slice())
            .unwrap_or(&[]);
        let mut claimed = vec![false; hex_enemies.len()];
        enemy_token_ids
            .iter()
            .map(|token_id| {
                if let Some(pos) = hex_enemies
                    .iter()
                    .enumerate()
                    .position(|(idx, he)| !claimed[idx] && he.token_id == *token_id)
                {
                    claimed[pos] = true;
                    CombatEnemyEntry::map_token(hex_coord, token_id.clone(), false)
                } else {
                    CombatEnemyEntry::encounter_only(token_id.clone(), false)
                }
            })
            .collect()
    } else {
        enemy_token_ids
            .iter()
            .map(|token_id| CombatEnemyEntry::encounter_only(token_id.clone(), false))
            .collect()
    };

    execute_enter_combat_entries(
        state,
        player_idx,
        &entries,
        is_fortified,
        combat_hex_coord,
        options,
    )
}

// =============================================================================
// Enemy defeat settlement
// =============================================================================

/// Outcome of settling one or more newly defeated enemies in combat.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub(crate) struct DefeatSettlement {
    /// Total fame awarded (base enemy fame + FamePerEnemyDefeated + ScoutFameBonus).
    pub total_fame_gained: u32,
    /// Number of newly defeated non-summoned enemies settled.
    pub non_summoned_count: u32,
    /// For each newly defeated enemy settled, whether it was summoned.
    pub defeated_summoned_flags: Vec<bool>,
}

/// Whether `enemy` counts as a city garrison defender that yields a shield token on defeat.
///
/// When a combat includes conquest-required garrison enemies, only those non-summoned
/// defenders award city shields (provoked rampaging and summoned enemies award none).
/// When no enemy is marked required (legacy test fixtures), all non-summoned enemies qualify.
fn is_city_shield_eligible(enemy: &CombatEnemy, has_any_required: bool) -> bool {
    if has_any_required {
        enemy.is_required_for_conquest && !enemy.is_summoned()
    } else {
        !enemy.is_summoned()
    }
}

/// Collect chronological player IDs for city-shield-eligible defeats from
/// `combat.defeat_order`, deduplicating by enemy index and skipping rampaging
/// and summoned enemies.
pub(crate) fn collect_city_shield_owners(combat: &CombatState) -> Vec<PlayerId> {
    let has_any_required = combat.enemies.iter().any(|e| e.is_required_for_conquest);
    let mut owners = Vec::new();
    let mut recorded_indices = vec![false; combat.enemies.len()];

    for (instance_id, player_id) in &combat.defeat_order {
        if let Some((idx, enemy)) = combat
            .enemies
            .iter()
            .enumerate()
            .find(|(_, e)| e.instance_id == *instance_id)
        {
            if !recorded_indices[idx]
                && enemy.is_defeated
                && is_city_shield_eligible(enemy, has_any_required)
            {
                recorded_indices[idx] = true;
                owners.push(player_id.clone());
            }
        }
    }

    owners
}

/// Settle one or more enemies defeated in combat across all defeat paths
/// (`ResolveAttack`, `BurningShieldMode::Destroy`, `DefeatIfBlocked`, and
/// `SelectCombatEnemy` `template.defeat`).
///
/// Validates all indices before mutating state, skips enemies already marked
/// defeated, records each new defeat in `combat.defeat_order`, and applies base
/// Fame, `FamePerEnemyDefeated`, `ScoutFameBonus`, clamped reputation modifiers,
/// and `enemies_defeated_this_turn` consistently.
pub(crate) fn settle_defeated_enemies(
    state: &mut GameState,
    player_idx: usize,
    enemy_indices: &[usize],
) -> Result<DefeatSettlement, ApplyError> {
    let defeated_by = state
        .players
        .get(player_idx)
        .ok_or_else(|| {
            ApplyError::InternalError(format!(
                "settle_defeated_enemies: player index {player_idx} out of bounds"
            ))
        })?
        .id
        .clone();
    let combat = state
        .combat
        .as_deref_mut()
        .ok_or_else(|| ApplyError::InternalError("settle_defeated_enemies: not in combat".into()))?;

    if let Some(&bad_idx) = enemy_indices
        .iter()
        .find(|&&idx| idx >= combat.enemies.len())
    {
        return Err(ApplyError::InternalError(format!(
            "settle_defeated_enemies: enemy index {bad_idx} out of bounds"
        )));
    }

    let mut base_fame = 0u32;
    let mut rep_delta = 0i32;
    let mut non_summoned_count = 0u32;
    let mut defeated_summoned_flags = Vec::with_capacity(enemy_indices.len());
    let mut non_summoned_indices = Vec::with_capacity(enemy_indices.len());

    for &idx in enemy_indices {
        let enemy = &mut combat.enemies[idx];
        if enemy.is_defeated {
            continue;
        }
        enemy.is_defeated = true;
        let instance_id = enemy.instance_id.clone();
        let is_summoned = enemy.is_summoned();
        if !is_summoned {
            non_summoned_count += 1;
            non_summoned_indices.push(idx);
            if let Some(def) = get_enemy(enemy.enemy_id.as_str()) {
                base_fame += def.fame;
                rep_delta += def.reputation_bonus.unwrap_or(0) as i32;
                rep_delta -= def.reputation_penalty.unwrap_or(0) as i32;
            }
        }
        defeated_summoned_flags.push(is_summoned);
        combat
            .defeat_order
            .push((instance_id, defeated_by.clone()));
    }

    if defeated_summoned_flags.is_empty() {
        return Ok(DefeatSettlement::default());
    }

    let player = &mut state.players[player_idx];
    let bonus_fame = count_fame_per_enemy_bonus(
        &state.active_modifiers,
        &player.id,
        &defeated_summoned_flags,
    );
    let non_summoned_enemy_ids: Vec<&str> = non_summoned_indices
        .iter()
        .map(|&idx| combat.enemies[idx].enemy_id.as_str())
        .collect();
    let scout_bonus = count_scout_fame_bonus(
        &state.active_modifiers,
        &player.id,
        &non_summoned_enemy_ids,
    );
    let total_fame_gained = base_fame + bonus_fame + scout_bonus;

    if total_fame_gained > 0 {
        player.fame += total_fame_gained;
        combat.fame_gained += total_fame_gained;
    }
    if non_summoned_count > 0 {
        player.enemies_defeated_this_turn += non_summoned_count;
    }
    if rep_delta != 0 {
        player.reputation = (player.reputation as i32 + rep_delta).clamp(-7, 7) as i8;
    }

    Ok(DefeatSettlement {
        total_fame_gained,
        non_summoned_count,
        defeated_summoned_flags,
    })
}

/// Count bonus fame from `FamePerEnemyDefeated` modifiers for defeated enemies.
fn count_fame_per_enemy_bonus(
    modifiers: &[mk_types::modifier::ActiveModifier],
    player_id: &PlayerId,
    defeated_summoned_flags: &[bool],
) -> u32 {
    use mk_types::modifier::ModifierEffect;

    let mut total_bonus = 0u32;
    for m in crate::modifiers::modifiers_for(
        modifiers,
        crate::modifiers::ModifierTarget::Player(player_id),
    ) {
        if let ModifierEffect::FamePerEnemyDefeated {
            fame_per_enemy,
            exclude_summoned,
        } = &m.effect
        {
            let eligible_count = if *exclude_summoned {
                defeated_summoned_flags
                    .iter()
                    .filter(|&&is_summoned| !is_summoned)
                    .count()
            } else {
                defeated_summoned_flags.len()
            };
            total_bonus += fame_per_enemy * eligible_count as u32;
        }
    }
    total_bonus
}

/// Count bonus fame from `ScoutFameBonus` modifiers when matching non-summoned enemies are defeated.
fn count_scout_fame_bonus(
    modifiers: &[mk_types::modifier::ActiveModifier],
    player_id: &PlayerId,
    defeated_enemy_ids: &[&str],
) -> u32 {
    use mk_types::modifier::ModifierEffect;

    let mut total = 0u32;
    for m in crate::modifiers::modifiers_for(
        modifiers,
        crate::modifiers::ModifierTarget::Player(player_id),
    ) {
        if let ModifierEffect::ScoutFameBonus {
            revealed_enemy_ids,
            fame,
        } = &m.effect
        {
            if defeated_enemy_ids
                .iter()
                .any(|&eid| revealed_enemy_ids.iter().any(|r| r == eid))
            {
                total += fame;
            }
        }
    }
    total
}

// =============================================================================
// Tests
// =============================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use mk_data::enemies::{
        ENEMY_DIGGERS, ENEMY_GUARDSMEN, ENEMY_HEROES, ENEMY_HYDRA, ENEMY_PROWLERS, ENEMY_THUGS_GRAY, ENEMY_WOLF_RIDERS,
    };
    use mk_data::enemy_piles::format_enemy_token_id;
    use crate::setup::create_solo_game;
    use mk_types::enums::Hero;

    fn setup_playing_game() -> GameState {
        let mut state = create_solo_game(42, Hero::Arythea);
        state.round_phase = RoundPhase::PlayerTurns;
        state
    }

    #[test]
    fn enter_combat_creates_combat_state() {
        let mut state = setup_playing_game();
        let tokens = vec![
            EnemyTokenId::from(format_enemy_token_id(ENEMY_DIGGERS, 1)),
            EnemyTokenId::from(format_enemy_token_id(ENEMY_PROWLERS, 2)),
        ];

        execute_enter_combat(
            &mut state, 0, &tokens, false, None, Default::default(),
        ).unwrap();

        let combat = state.combat.as_ref().unwrap();
        assert_eq!(combat.enemies.len(), 2);
        assert_eq!(combat.enemies[0].instance_id.as_str(), "enemy_0");
        assert_eq!(combat.enemies[0].enemy_id.as_str(), ENEMY_DIGGERS);
        assert_eq!(combat.enemies[1].instance_id.as_str(), "enemy_1");
        assert_eq!(combat.enemies[1].enemy_id.as_str(), ENEMY_PROWLERS);
        assert_eq!(combat.phase, CombatPhase::RangedSiege);
    }

    #[test]
    fn enter_combat_clears_healing_points() {
        let mut state = setup_playing_game();
        state.players[0].healing_points = 5;
        let tokens = vec![EnemyTokenId::from(format_enemy_token_id(ENEMY_DIGGERS, 1))];

        execute_enter_combat(
            &mut state, 0, &tokens, false, None, Default::default(),
        ).unwrap();

        assert_eq!(state.players[0].healing_points, 0);
    }

    #[test]
    fn enter_combat_fortified() {
        let mut state = setup_playing_game();
        let tokens = vec![EnemyTokenId::from(format_enemy_token_id(ENEMY_GUARDSMEN, 1))];

        execute_enter_combat(
            &mut state, 0, &tokens, true, None, Default::default(),
        ).unwrap();

        assert!(state.combat.as_ref().unwrap().is_at_fortified_site);
    }

    #[test]
    fn enter_combat_multi_attack_enemy() {
        let mut state = setup_playing_game();
        let tokens = vec![EnemyTokenId::from(format_enemy_token_id(ENEMY_HYDRA, 1))];

        execute_enter_combat(
            &mut state, 0, &tokens, false, None, Default::default(),
        ).unwrap();

        let enemy = &state.combat.as_ref().unwrap().enemies[0];
        assert_eq!(enemy.attacks_blocked.len(), 3);
        assert_eq!(enemy.attacks_damage_assigned.len(), 3);
        assert_eq!(enemy.attacks_cancelled.len(), 3);
    }

    #[test]
    fn enter_combat_single_attack_enemy() {
        let mut state = setup_playing_game();
        let tokens = vec![EnemyTokenId::from(format_enemy_token_id(ENEMY_DIGGERS, 1))];

        execute_enter_combat(
            &mut state, 0, &tokens, false, None, Default::default(),
        ).unwrap();

        let enemy = &state.combat.as_ref().unwrap().enemies[0];
        assert_eq!(enemy.attacks_blocked.len(), 1);
    }

    #[test]
    fn enter_combat_no_enemies_error() {
        let mut state = setup_playing_game();
        let result = execute_enter_combat(
            &mut state, 0, &[], false, None, Default::default(),
        );
        assert_eq!(result, Err(CombatError::NoEnemies));
    }

    #[test]
    fn enter_combat_unknown_enemy_error() {
        let mut state = setup_playing_game();
        let tokens = vec![EnemyTokenId::from("nonexistent_1")];
        let result = execute_enter_combat(
            &mut state, 0, &tokens, false, None, Default::default(),
        );
        assert!(matches!(result, Err(CombatError::UnknownEnemy(_))));
    }

    #[test]
    fn enter_combat_with_hex_coord() {
        let mut state = setup_playing_game();
        let tokens = vec![EnemyTokenId::from(format_enemy_token_id(ENEMY_WOLF_RIDERS, 1))];
        let hex = HexCoord::new(1, -1);

        execute_enter_combat(
            &mut state, 0, &tokens, false, Some(hex), Default::default(),
        ).unwrap();

        assert_eq!(state.combat.as_ref().unwrap().combat_hex_coord, Some(hex));
    }

    #[test]
    fn settle_defeated_enemies_validates_all_indices_before_mutating() {

        let mut state = setup_playing_game();
        execute_enter_combat(
            &mut state,
            0,
            &[EnemyTokenId::from(format_enemy_token_id(ENEMY_PROWLERS, 1))],
            false,
            None,
            Default::default(),
        )
        .unwrap();
        state.players[0].fame = 0;
        state.players[0].enemies_defeated_this_turn = 0;

        let err = settle_defeated_enemies(&mut state, 0, &[0, 99]).unwrap_err();
        assert!(matches!(err, ApplyError::InternalError(_)));
        assert!(!state.combat.as_ref().unwrap().enemies[0].is_defeated);
        assert!(state.combat.as_ref().unwrap().defeat_order.is_empty());
        assert_eq!(state.players[0].fame, 0);
        assert_eq!(state.combat.as_ref().unwrap().fame_gained, 0);
        assert_eq!(state.players[0].enemies_defeated_this_turn, 0);

        let player_err = settle_defeated_enemies(&mut state, 99, &[0]).unwrap_err();
        assert!(matches!(player_err, ApplyError::InternalError(_)));
        assert!(!state.combat.as_ref().unwrap().enemies[0].is_defeated);
        assert!(state.combat.as_ref().unwrap().defeat_order.is_empty());
    }

    #[test]
    fn settle_defeated_enemies_skips_already_defeated_and_duplicate_indices() {

        let mut state = setup_playing_game();
        execute_enter_combat(
            &mut state,
            0,
            &[EnemyTokenId::from(format_enemy_token_id(ENEMY_THUGS_GRAY, 1))],
            false,
            None,
            Default::default(),
        )
        .unwrap();
        state.players[0].fame = 0;
        state.players[0].reputation = 0;
        state.players[0].enemies_defeated_this_turn = 0;

        // Duplicate index in one call must only settle once.
        let first = settle_defeated_enemies(&mut state, 0, &[0, 0]).unwrap();
        assert_eq!(first.total_fame_gained, 2);
        assert_eq!(first.non_summoned_count, 1);
        assert_eq!(first.defeated_summoned_flags, vec![false]);
        assert_eq!(state.players[0].fame, 2);
        assert_eq!(state.combat.as_ref().unwrap().fame_gained, 2);
        assert_eq!(state.players[0].reputation, 1);
        assert_eq!(state.players[0].enemies_defeated_this_turn, 1);
        assert_eq!(
            state.combat.as_ref().unwrap().defeat_order,
            vec![(
                state.combat.as_ref().unwrap().enemies[0].instance_id.clone(),
                state.players[0].id.clone()
            )]
        );

        // Subsequent call on an already-defeated enemy is a no-op.
        let second = settle_defeated_enemies(&mut state, 0, &[0]).unwrap();
        assert_eq!(second, DefeatSettlement::default());
        assert_eq!(state.players[0].fame, 2);
        assert_eq!(state.players[0].reputation, 1);
        assert_eq!(state.players[0].enemies_defeated_this_turn, 1);
        assert_eq!(state.combat.as_ref().unwrap().defeat_order.len(), 1);
    }

    #[test]
    fn settle_defeated_enemies_outside_combat_returns_err() {
        let mut state = setup_playing_game();
        state.combat = None;
        let err = settle_defeated_enemies(&mut state, 0, &[0]).unwrap_err();
        assert!(matches!(err, ApplyError::InternalError(_)));
    }

    #[test]
    fn settle_defeated_enemies_applies_reputation_penalty_and_skips_summoned_fame() {
        const SUMMONER_ID: &str = "enemy_summoner";

        let mut state = setup_playing_game();
        execute_enter_combat(
            &mut state,
            0,
            &[
                EnemyTokenId::from(format_enemy_token_id(ENEMY_HEROES, 1)),
                EnemyTokenId::from(format_enemy_token_id(ENEMY_PROWLERS, 1)),
            ],
            false,
            None,
            Default::default(),
        )
        .unwrap();
        state.combat.as_mut().unwrap().enemies[1].summoned_by_instance_id =
            Some(CombatInstanceId::from(SUMMONER_ID));
        state.players[0].fame = 0;
        state.players[0].reputation = 0;
        state.players[0].enemies_defeated_this_turn = 0;

        // Summoned prowlers grants 0 fame, 0 reputation, and 0 defeat count.
        let summoned = settle_defeated_enemies(&mut state, 0, &[1]).unwrap();
        assert_eq!(summoned.total_fame_gained, 0);
        assert_eq!(summoned.non_summoned_count, 0);
        assert_eq!(summoned.defeated_summoned_flags, vec![true]);
        assert!(state.combat.as_ref().unwrap().enemies[1].is_defeated);
        assert_eq!(state.players[0].fame, 0);
        assert_eq!(state.combat.as_ref().unwrap().fame_gained, 0);
        assert_eq!(state.players[0].reputation, 0);
        assert_eq!(state.players[0].enemies_defeated_this_turn, 0);

        // Non-summoned heroes grants base fame 5, reputation penalty -1, and defeat count +1.
        let heroes = settle_defeated_enemies(&mut state, 0, &[0]).unwrap();
        assert_eq!(heroes.total_fame_gained, 5);
        assert_eq!(heroes.non_summoned_count, 1);
        assert_eq!(heroes.defeated_summoned_flags, vec![false]);
        assert!(state.combat.as_ref().unwrap().enemies[0].is_defeated);
        assert_eq!(state.players[0].fame, 5);
        assert_eq!(state.combat.as_ref().unwrap().fame_gained, 5);
        assert_eq!(state.players[0].reputation, -1);
        assert_eq!(state.players[0].enemies_defeated_this_turn, 1);
    }
}
