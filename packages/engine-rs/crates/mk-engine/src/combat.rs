//! Combat entry — `execute_enter_combat()`.
//!
//! Creates a CombatState from enemy token IDs, matching TS `createCombatState()`.

use std::collections::BTreeMap;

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
// Tests
// =============================================================================

#[cfg(test)]
mod tests {
    use super::*;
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
            EnemyTokenId::from("diggers_1"),
            EnemyTokenId::from("prowlers_2"),
        ];

        execute_enter_combat(
            &mut state, 0, &tokens, false, None, Default::default(),
        ).unwrap();

        let combat = state.combat.as_ref().unwrap();
        assert_eq!(combat.enemies.len(), 2);
        assert_eq!(combat.enemies[0].instance_id.as_str(), "enemy_0");
        assert_eq!(combat.enemies[0].enemy_id.as_str(), "diggers");
        assert_eq!(combat.enemies[1].instance_id.as_str(), "enemy_1");
        assert_eq!(combat.enemies[1].enemy_id.as_str(), "prowlers");
        assert_eq!(combat.phase, CombatPhase::RangedSiege);
    }

    #[test]
    fn enter_combat_clears_healing_points() {
        let mut state = setup_playing_game();
        state.players[0].healing_points = 5;
        let tokens = vec![EnemyTokenId::from("diggers_1")];

        execute_enter_combat(
            &mut state, 0, &tokens, false, None, Default::default(),
        ).unwrap();

        assert_eq!(state.players[0].healing_points, 0);
    }

    #[test]
    fn enter_combat_fortified() {
        let mut state = setup_playing_game();
        let tokens = vec![EnemyTokenId::from("guardsmen_1")];

        execute_enter_combat(
            &mut state, 0, &tokens, true, None, Default::default(),
        ).unwrap();

        assert!(state.combat.as_ref().unwrap().is_at_fortified_site);
    }

    #[test]
    fn enter_combat_multi_attack_enemy() {
        let mut state = setup_playing_game();
        let tokens = vec![EnemyTokenId::from("hydra_1")];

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
        let tokens = vec![EnemyTokenId::from("diggers_1")];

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
        let tokens = vec![EnemyTokenId::from("wolf_riders_1")];
        let hex = HexCoord::new(1, -1);

        execute_enter_combat(
            &mut state, 0, &tokens, false, Some(hex), Default::default(),
        ).unwrap();

        assert_eq!(state.combat.as_ref().unwrap().combat_hex_coord, Some(hex));
    }
}
