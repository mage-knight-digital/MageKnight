//! Combat entry — `execute_enter_combat()`.
//!
//! Creates a CombatState from enemy token IDs, matching TS `createCombatState()`.

use std::collections::{BTreeMap, BTreeSet};

use crate::action_result::ApplyError;
use mk_data::enemies::{attack_count, get_enemy};
use mk_data::enemy_piles::enemy_id_from_token;
use mk_data::pile_helpers::TokenPileStore;
use mk_data::volkare_attack::{get_volkare_attack_def, ENEMY_VOLKARE};
use mk_types::enums::*;
use mk_types::events::GameEvent;
use mk_types::hex::HexCoord;
use mk_types::ids::*;
use mk_types::state::*;

// =============================================================================
// Error type
// =============================================================================

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CombatError {
    UnknownEnemy(String),
    InvalidLeaderLevel { faction: Faction, level: u8 },
    MissingEnemyToken,
    NoEnemies,
    VolkareNotActive,
    InvalidVolkareTroop(EnemyTokenId),
}

// =============================================================================
// Options
// =============================================================================

/// Options for entering combat.
pub struct EnterCombatOptions {
    pub units_allowed: bool,
    pub allowed_unit_instance_id: Option<UnitInstanceId>,
    pub maze_path: Option<MazePath>,
    pub night_mana_rules: bool,
    pub is_wall_fortified: bool,
    pub assault_origin: Option<HexCoord>,
    pub discard_enemies_on_failure: bool,
    pub combat_context: CombatContext,
    pub enemy_assignments: Option<BTreeMap<String, Vec<String>>>,
    pub cooperative_participants: Vec<PlayerId>,
    pub active_cooperative_participant_idx: Option<usize>,
    pub city_color: Option<BasicManaColor>,
    pub secondary_city_color: Option<BasicManaColor>,
    /// Per-enemy defeat Fame multiplier (`1` default, `2` for Druid Nights Incantation).
    pub fame_multiplier: u32,
}

impl Default for EnterCombatOptions {
    fn default() -> Self {
        Self {
            units_allowed: true,
            allowed_unit_instance_id: None,
            maze_path: None,
            night_mana_rules: false,
            is_wall_fortified: false,
            assault_origin: None,
            discard_enemies_on_failure: false,
            combat_context: CombatContext::Standard,
            enemy_assignments: None,
            cooperative_participants: Vec::new(),
            active_cooperative_participant_idx: None,
            city_color: None,
            secondary_city_color: None,
            fame_multiplier: 1,
        }
    }
}

/// Abstraction over `Vec<HexEnemy>` (Volkare army) and `ArrayVec<HexEnemy, N>` (hex garrisons)
/// for one-for-one token removal and discard.
pub(crate) trait HexEnemyList {
    fn as_slice(&self) -> &[HexEnemy];
    fn remove_at(&mut self, index: usize) -> HexEnemy;
}

impl HexEnemyList for Vec<HexEnemy> {
    fn as_slice(&self) -> &[HexEnemy] {
        self.as_slice()
    }

    fn remove_at(&mut self, index: usize) -> HexEnemy {
        self.remove(index)
    }
}

impl<const N: usize> HexEnemyList for arrayvec::ArrayVec<HexEnemy, N> {
    fn as_slice(&self) -> &[HexEnemy] {
        self.as_slice()
    }

    fn remove_at(&mut self, index: usize) -> HexEnemy {
        self.remove(index)
    }
}

/// Remove `tokens_to_remove` one-for-one by exact `EnemyTokenId` and return each
/// removed `(EnemyTokenId, EnemyColor)` in removal order.
pub(crate) fn remove_enemy_tokens<L: HexEnemyList>(
    enemies: &mut L,
    tokens_to_remove: &[EnemyTokenId],
) -> Vec<(EnemyTokenId, EnemyColor)> {
    let mut removed_tokens = Vec::new();
    for token_id in tokens_to_remove {
        if let Some(pos) = enemies
            .as_slice()
            .iter()
            .position(|he| he.token_id == *token_id)
        {
            let removed = enemies.remove_at(pos);
            removed_tokens.push((removed.token_id, removed.color));
        }
    }
    removed_tokens
}

/// Remove `tokens_to_remove` one-for-one by exact `EnemyTokenId` and discard each
/// removed token to its color discard pile, preserving removal order.
pub(crate) fn remove_and_discard_enemy_tokens<L: HexEnemyList>(
    enemies: &mut L,
    enemy_tokens: &mut EnemyTokenPiles,
    tokens_to_remove: &[EnemyTokenId],
) -> Vec<(EnemyTokenId, EnemyColor)> {
    let removed_tokens = remove_enemy_tokens(enemies, tokens_to_remove);
    for (token_id, color) in &removed_tokens {
        enemy_tokens.discard_token(*color, token_id);
    }
    removed_tokens
}

/// Return `token`'s underlying physical enemy token (if any) to its discard pile.
pub(crate) fn discard_kept_enemy_token(
    token: &KeptEnemyToken,
    enemy_tokens: &mut EnemyTokenPiles,
) {
    if let Some(ref token_id) = token.token_id {
        if let Some(def) = get_enemy(token.enemy_id.as_str()) {
            enemy_tokens.discard_token(def.color, token_id);
        }
    }
}

/// Flush any unkept defeated enemy tokens held from this turn back to `enemy_tokens`.
pub(crate) fn flush_keepable_enemy_tokens(
    player: &mut PlayerState,
    enemy_tokens: &mut EnemyTokenPiles,
) {
    for token in player.keepable_enemy_tokens.drain(..) {
        discard_kept_enemy_token(&token, enemy_tokens);
    }
}

fn player_has_card(player: &PlayerState, card_id: &str) -> bool {
    let matches = |c: &CardId| c.as_str() == card_id;
    player.hand.iter().any(matches)
        || player.deck.iter().any(matches)
        || player.discard.iter().any(matches)
        || player.play_area.iter().any(matches)
}

fn player_has_circlet_access(state: &GameState, player_idx: usize) -> bool {
    let player = &state.players[player_idx];
    if player_has_card(player, mk_data::cards::CARD_CIRCLET_OF_PROFICIENCY) {
        return true;
    }
    match player.mysterious_box_state.as_ref() {
        Some(box_state) => {
            box_state.used_as == MysteriousBoxUsage::Unused
                && box_state.revealed_artifact_id.as_str()
                    == mk_data::cards::CARD_CIRCLET_OF_PROFICIENCY
        }
        None => {
            crate::setup::has_available_artifacts(&state.decks)
                && player_has_card(player, mk_data::cards::CARD_MYSTERIOUS_BOX)
        }
    }
}

/// Whether `player_idx` could legitimately keep a defeated enemy via Puppet Master
/// this turn (owns it off turn-cooldown, or has Circlet / unrevealed Mysterious Box
/// access while Puppet Master is owned or in the common offer).
/// Keeps enemy token piles untouched when Puppet Master cannot be activated this turn;
/// intentionally does not peek at hidden `decks.artifact_deck` for late Circlet draws.
fn player_can_keep_enemies(state: &GameState, player_idx: usize) -> bool {
    let player = &state.players[player_idx];
    let owns_pm = player
        .skills
        .iter()
        .any(|s| s.as_str() == mk_data::skills::SKILL_KRANG_PUPPET_MASTER);
    if owns_pm
        && !player
            .skill_cooldowns
            .used_this_turn
            .iter()
            .any(|s| s.as_str() == mk_data::skills::SKILL_KRANG_PUPPET_MASTER)
    {
        return true;
    }
    let pm_borrowable = owns_pm
        || state
            .offers
            .common_skills
            .iter()
            .any(|s| s.as_str() == mk_data::skills::SKILL_KRANG_PUPPET_MASTER);
    pm_borrowable && player_has_circlet_access(state, player_idx)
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
    pub origin: CombatEnemyOrigin,
    pub is_required_for_conquest: bool,
    pub is_wall_fortified: bool,
}

impl CombatEnemyEntry {
    /// Mark whether this specific enemy is fortified by a wall separating it from the hero.
    pub fn with_wall_fortified(mut self, is_wall_fortified: bool) -> Self {
        self.is_wall_fortified = is_wall_fortified;
        self
    }

    pub fn faction_leader(
        faction: Faction,
        level: u8,
        hex_coord: Option<HexCoord>,
        is_required_for_conquest: bool,
    ) -> Self {
        Self {
            origin: CombatEnemyOrigin::FactionLeader { faction, level, hex_coord },
            is_required_for_conquest,
            is_wall_fortified: false,
        }
    }

    pub(crate) fn definition(&self) -> Result<&'static mk_data::enemies::EnemyDefinition, CombatError> {
        use crate::combat_resolution::enemy_definition_for_origin;

        if let CombatEnemyOrigin::FactionLeader { faction, level, .. } = self.origin {
            let id = mk_data::faction_leaders::leader_id_for_faction(faction);
            return enemy_definition_for_origin(&self.origin, id)
                .ok_or(CombatError::InvalidLeaderLevel { faction, level });
        }
        let token = self.origin.token_id().ok_or(CombatError::MissingEnemyToken)?;
        let id = enemy_id_from_token(token);
        enemy_definition_for_origin(&self.origin, &id).ok_or(CombatError::UnknownEnemy(id))
    }

    /// Construct an entry linked to a specific map hex and token ID.
    pub fn map_token(
        hex_coord: HexCoord,
        token_id: EnemyTokenId,
        is_required_for_conquest: bool,
    ) -> Self {
        Self {
            origin: CombatEnemyOrigin::MapToken {
                hex_coord,
                token_id,
            },
            is_required_for_conquest,
            is_wall_fortified: false,
        }
    }

    /// Construct an encounter-only entry not linked to any map hex.
    pub fn encounter_only(token_id: EnemyTokenId, is_required_for_conquest: bool) -> Self {
        Self {
            origin: CombatEnemyOrigin::EncounterOnly {
                token_id: Some(token_id),
            },
            is_required_for_conquest,
            is_wall_fortified: false,
        }
    }

    /// Construct a pursuing enemy entry linked to `GameState::pursuing_enemies` (`#515`).
    pub fn pursuer(pursuer_id: u64, token_id: EnemyTokenId, color: EnemyColor) -> Self {
        Self {
            origin: CombatEnemyOrigin::Pursuer {
                pursuer_id,
                token_id,
                color,
            },
            is_required_for_conquest: false,
            is_wall_fortified: false,
        }
    }

    /// Construct an Incantation enemy entry (Druid Nights: not summoned, returns to discard).
    pub fn incantation(token_id: EnemyTokenId, color: EnemyColor) -> Self {
        Self {
            origin: CombatEnemyOrigin::Incantation { token_id, color },
            is_required_for_conquest: false,
            is_wall_fortified: false,
        }
    }
}

// =============================================================================
// Enter combat
// =============================================================================

/// Resolve `entries` into indexed `CombatEnemy` values, validating every enemy ID before mutation.
/// When `force_required_for_conquest` is `Some(flag)`, it overrides each entry's conquest flag.
fn build_entry_enemies(
    entries: &[CombatEnemyEntry],
    index_offset: usize,
    force_required_for_conquest: Option<bool>,
) -> Result<Vec<CombatEnemy>, CombatError> {
    let mut enemies = Vec::with_capacity(entries.len());
    for (i, entry) in entries.iter().enumerate() {
        let def = entry.definition()?;
        enemies.push(build_combat_enemy(
            CombatInstanceId::from(format!("enemy_{}", index_offset + i)),
            EnemyId::from(def.id),
            attack_count(def),
            force_required_for_conquest.unwrap_or(entry.is_required_for_conquest),
            None,
            entry.origin.clone(),
        ));
    }
    Ok(enemies)
}

/// Compute combat-level `is_wall_fortified` and per-enemy `wall_fortified_enemy_ids`.
///
/// When no entry carries its own wall flag, returns an empty set so `enemy_fortification`
/// applies `combat.is_wall_fortified` to all eligible enemies. When any entry carries
/// `is_wall_fortified`, tracks exact instance IDs so a walled challenged rampager does not
/// leak wall fortification onto unwalled troops or provoked rampagers (and vice versa).
fn compute_wall_fortified_enemy_ids<'a>(
    enemies: &[CombatEnemy],
    entries: impl IntoIterator<Item = &'a CombatEnemyEntry>,
    options_is_wall_fortified: bool,
    only_required_gets_combat_wall: bool,
) -> (bool, BTreeSet<CombatInstanceId>) {
    let mut wall_fortified_enemy_ids = BTreeSet::new();
    let mut any_entry_wall = false;
    for (enemy, entry) in enemies.iter().zip(entries) {
        if entry.is_wall_fortified {
            any_entry_wall = true;
            wall_fortified_enemy_ids.insert(enemy.instance_id.clone());
        } else if options_is_wall_fortified
            && (!only_required_gets_combat_wall || enemy.is_required_for_conquest)
        {
            wall_fortified_enemy_ids.insert(enemy.instance_id.clone());
        }
    }
    if !any_entry_wall {
        wall_fortified_enemy_ids.clear();
    }
    (
        options_is_wall_fortified || any_entry_wall,
        wall_fortified_enemy_ids,
    )
}

/// Finalize combat entry: clear unspent healing (rulebook), discard any previous
/// `completed_combat` snapshot, and install the active `CombatState`.
fn install_combat_state(state: &mut GameState, player_idx: usize, combat: CombatState) {
    state.players[player_idx].healing_points = 0;
    state.completed_combat = None;
    state.combat_garrison_raw_fame = 0;
    state.combat = Some(Box::new(combat));
}

/// Enter combat with explicit per-enemy provenance entries.
///
/// Steps:
/// 1. Resolve each token or leader dial before mutating state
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

    // The level frozen into the entry must be the dial's live marker, or Shield marks
    // would land on levels the leader's stats do not describe.
    for entry in entries {
        if let CombatEnemyOrigin::FactionLeader { faction, level, .. } = entry.origin {
            let stale = state
                .faction_leaders
                .get(&faction)
                .is_some_and(|leader| leader.defeated || leader.current_level != level);
            if stale {
                return Err(CombatError::InvalidLeaderLevel { faction, level });
            }
        }
    }

    let enemies = build_entry_enemies(entries, 0, None)?;

    let (is_wall_fortified, wall_fortified_enemy_ids) = compute_wall_fortified_enemy_ids(
        &enemies,
        entries,
        options.is_wall_fortified,
        options.assault_origin.is_some(),
    );

    let interactive_combat = (entries.len() == 1
        && !matches!(
            options.combat_context,
            CombatContext::CooperativeAssault
                | CombatContext::Volkare
                | CombatContext::GhostlyAttack
        ))
        .then(|| resolve_interactive_combat_overseer(state, &state.players[player_idx].id))
        .flatten()
        .map(|overseer_id| InteractiveCombatState {
            overseer_id,
            target_enemy_instance_id: enemies[0].instance_id.clone(),
            selected_color: None,
            reveal_status: InteractiveCombatRevealStatus::AwaitingSelection,
            bonus_fame_settled: false,
        });

    let combat = CombatState {
        phase: CombatPhase::RangedSiege,
        enemies,
        is_at_fortified_site: is_fortified,
        is_wall_fortified,
        wall_fortified_enemy_ids,
        units_allowed: options.units_allowed,
        allowed_unit_instance_id: options.allowed_unit_instance_id,
        maze_path: options.maze_path,
        night_mana_rules: options.night_mana_rules,
        assault_origin: options.assault_origin,
        combat_hex_coord,
        discard_enemies_on_failure: options.discard_enemies_on_failure,
        combat_context: options.combat_context,
        fame_multiplier: options.fame_multiplier,
        enemy_assignments: options.enemy_assignments,
        cooperative_participants: options.cooperative_participants,
        active_cooperative_participant_idx: options.active_cooperative_participant_idx,
        city_color: options.city_color,
        interactive_combat,
        secondary_city_color: options.secondary_city_color,
        ..CombatState::default()
    };

    install_combat_state(state, player_idx, combat);

    Ok(())
}

/// Resolve the overseeing player for the Interactive Combat variant (`#488`):
/// the closest distinct human player preceding `fighting_player_id` in cyclic `state.turn_order`.
/// Non-player actors (Dummy player, General Volkare) are skipped.
pub fn resolve_interactive_combat_overseer(
    state: &GameState,
    fighting_player_id: &PlayerId,
) -> Option<PlayerId> {
    if !state.scenario_config.interactive_combat_enabled || state.players.len() < 2 {
        return None;
    }
    let len = state.turn_order.len();
    let pos = state
        .turn_order
        .iter()
        .position(|id| id == fighting_player_id)?;
    for step in 1..len {
        let candidate = &state.turn_order[(pos + len - step) % len];
        if candidate != fighting_player_id && state.players.iter().any(|p| p.id == *candidate) {
            return Some(candidate.clone());
        }
    }
    None
}

/// Settle deferred `+1` Interactive Combat bonus Fame if the target enemy is already defeated,
/// the die grants bonus Fame (`White | Red | Blue`), and the bonus has not yet been settled.
pub(crate) fn settle_interactive_combat_bonus_fame(state: &mut GameState, player_idx: usize) {
    let (is_garrison, combat_context) = {
        let Some(combat) = state.combat.as_deref() else {
            return;
        };
        let Some(ic) = combat.interactive_combat.as_ref() else {
            return;
        };
        if !ic.grants_fame_bonus() || ic.bonus_fame_settled {
            return;
        }
        let Some(target) = combat
            .enemies
            .iter()
            .find(|e| e.instance_id == ic.target_enemy_instance_id)
        else {
            return;
        };
        if !target.is_defeated || target.is_summoned() || target.is_volkare() {
            return;
        }
        (target.is_required_for_conquest, combat.combat_context)
    };

    let (amount, next_garrison_raw) = if is_garrison {
        crate::fame::garrison_fame_delta(combat_context, state.combat_garrison_raw_fame, 1)
    } else {
        (1, state.combat_garrison_raw_fame)
    };
    let cap = crate::fame::fame_cap_for_seals(&state.magical_seals);
    let actual = crate::fame::award_fame_to_player(&mut state.players[player_idx], amount, cap);
    if is_garrison {
        state.combat_garrison_raw_fame = next_garrison_raw;
    }
    if let Some(combat) = state.combat.as_deref_mut() {
        if let Some(ic) = combat.interactive_combat.as_mut() {
            ic.bonus_fame_settled = true;
        }
        if actual > 0 {
            combat.fame_gained += actual;
        }
    }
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

/// Options for entering combat against General Volkare and his troops (`#487`).
#[derive(Debug, Clone)]
pub struct VolkareCombatOptions {
    pub troop_token_ids: Vec<EnemyTokenId>,
    pub provoked_entries: Vec<CombatEnemyEntry>,
    pub pre_rolled_die: Option<ManaColor>,
    pub is_at_fortified_site: bool,
    pub is_wall_fortified: bool,
    pub assault_origin: Option<HexCoord>,
    pub combat_hex_coord: Option<HexCoord>,
    pub night_mana_rules: bool,
    pub units_allowed: bool,
}

impl Default for VolkareCombatOptions {
    fn default() -> Self {
        Self {
            troop_token_ids: Vec::new(),
            provoked_entries: Vec::new(),
            pre_rolled_die: None,
            is_at_fortified_site: false,
            is_wall_fortified: false,
            assault_origin: None,
            combat_hex_coord: None,
            night_mana_rules: false,
            units_allowed: true,
        }
    }
}

pub(crate) fn validate_volkare_troops<'a>(
    army: &VolkareArmyState,
    troop_token_ids: impl IntoIterator<Item = &'a EnemyTokenId>,
) -> Result<(), CombatError> {
    // Track remaining multiplicity of each army token so every requested troop matches a
    // distinct token currently in `volkare.army.tokens`.
    let mut available_troops: BTreeMap<&EnemyTokenId, usize> = BTreeMap::new();
    for token in &army.tokens {
        *available_troops.entry(&token.token_id).or_insert(0) += 1;
    }

    for token_id in troop_token_ids {
        match available_troops.get_mut(token_id) {
            Some(remaining) if *remaining > 0 => *remaining -= 1,
            _ => return Err(CombatError::InvalidVolkareTroop(token_id.clone())),
        }
    }
    Ok(())
}

/// Enter combat against General Volkare and a slice (or all) of his army tokens.
///
/// Validates Volkare's active state, non-empty `troop_token_ids`, enemy definitions,
/// and one-for-one membership of every requested troop token in `volkare.army.tokens`
/// before mutating `state` (mana die roll, army reveal, healing clear).
/// Returns the resolved Volkare mana die color driving his personal attack.
///
/// Callers (`#489`, `#490`, `#491`) should mark an irreversible undo checkpoint when
/// `options.pre_rolled_die.is_none()` or any token transitioned from unrevealed to revealed.
pub fn execute_enter_volkare_combat(
    state: &mut GameState,
    player_idx: usize,
    options: VolkareCombatOptions,
) -> Result<ManaColor, CombatError> {
    let Some(volkare) = state.volkare.as_ref().filter(|v| !v.is_defeated) else {
        return Err(CombatError::VolkareNotActive);
    };
    if options.troop_token_ids.is_empty() {
        return Err(CombatError::NoEnemies);
    }
    let Some(army) = volkare.army.as_ref().filter(|a| !a.is_defeated()) else {
        return Err(CombatError::VolkareNotActive);
    };

    // Validate all troop definitions and one-for-one army membership, then provoked definitions,
    // before mutating state.
    let troop_entries: Vec<CombatEnemyEntry> = options
        .troop_token_ids
        .into_iter()
        .map(|token_id| CombatEnemyEntry {
            origin: CombatEnemyOrigin::VolkareTroop { token_id },
            is_required_for_conquest: true,
            is_wall_fortified: false,
        })
        .collect();
    let mut enemies = Vec::with_capacity(troop_entries.len() + options.provoked_entries.len() + 1);
    enemies.extend(build_entry_enemies(&troop_entries, 0, None)?);
    validate_volkare_troops(
        army,
        troop_entries.iter().filter_map(|entry| entry.origin.token_id()),
    )?;
    enemies.extend(build_entry_enemies(
        &options.provoked_entries,
        enemies.len(),
        Some(false),
    )?);

    // Resolve Volkare's mana die (shared pre-roll or fresh RNG roll).
    let die_color = match options.pre_rolled_die {
        Some(color) => {
            if let Some(ref mut v) = state.volkare {
                v.mana_die = color;
            }
            color
        }
        None => crate::volkare::roll_volkare_mana_die(state)
            .ok_or(CombatError::VolkareNotActive)?,
    };

    if let Some(army) = state.volkare.as_mut().and_then(|v| v.army.as_mut()) {
        crate::volkare_army::reveal_all_volkare_tokens(army);
    }

    let (is_wall_fortified, wall_fortified_enemy_ids) = compute_wall_fortified_enemy_ids(
        &enemies,
        troop_entries.iter().chain(options.provoked_entries.iter()),
        options.is_wall_fortified,
        true,
    );

    let volkare_def = get_volkare_attack_def(die_color);
    enemies.push(build_combat_enemy(
        CombatInstanceId::from(VOLKARE_COMBAT_INSTANCE_ID),
        EnemyId::from(ENEMY_VOLKARE),
        attack_count(volkare_def),
        false,
        None,
        CombatEnemyOrigin::VolkarePersonal { die_color },
    ));

    let combat = CombatState {
        phase: CombatPhase::RangedSiege,
        enemies,
        is_at_fortified_site: options.is_at_fortified_site,
        is_wall_fortified,
        wall_fortified_enemy_ids,
        units_allowed: options.units_allowed,
        night_mana_rules: options.night_mana_rules,
        assault_origin: options.assault_origin,
        combat_hex_coord: options.combat_hex_coord,
        combat_context: CombatContext::Volkare,
        ..CombatState::default()
    };

    install_combat_state(state, player_idx, combat);

    Ok(die_color)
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
    /// Number of faction tokens drawn from defeating non-summoned faction enemies.
    pub faction_tokens_drawn: u32,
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
/// `combat.defeat_order`, skipping rampaging and summoned enemies.
///
/// Each enemy instance appears at most once in `combat.defeat_order` because
/// `settle_defeated_enemies` (its sole writer) skips already-defeated enemies.
pub(crate) fn collect_city_shield_owners(combat: &CombatState) -> Vec<PlayerId> {
    let has_any_required = combat.enemies.iter().any(|e| e.is_required_for_conquest);
    combat
        .defeat_order
        .iter()
        .filter_map(|(instance_id, player_id)| {
            let enemy = combat
                .enemies
                .iter()
                .find(|e| e.instance_id == *instance_id)?;
            (enemy.is_defeated && is_city_shield_eligible(enemy, has_any_required))
                .then(|| player_id.clone())
        })
        .collect()
}

/// Fame awarded for defeating a single non-summoned enemy under `config`.
///
/// Includes the +1 bonus from the Shades of Tezla "Just Fame" variant when active
/// and the enemy belongs to a faction.
pub(crate) fn enemy_defeat_fame(
    def: &mk_data::enemies::EnemyDefinition,
    config: &ScenarioConfig,
) -> u32 {
    def.fame + u32::from(crate::setup::is_just_fame_active(config) && def.faction.is_some())
}

/// Fame awarded for defeating a specific combat enemy instance under `config`.
///
/// Summons have no reward. Leader Fame is settled per level separately (#530).
/// `fame_multiplier` scales per-enemy defeat Fame (e.g. `2` for Druid Nights Incantation).
pub(crate) fn combat_enemy_defeat_fame(
    enemy: &CombatEnemy,
    def: &mk_data::enemies::EnemyDefinition,
    config: &ScenarioConfig,
    fame_multiplier: u32,
) -> u32 {
    if enemy.is_summoned() || enemy.is_faction_leader() {
        0
    } else {
        enemy_defeat_fame(def, config) * fame_multiplier
    }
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
    let record_keepable = player_can_keep_enemies(state, player_idx);
    let scenario_config = &state.scenario_config;
    let prev_garrison_raw = state.combat_garrison_raw_fame;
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
    let mut garrison_base_fame = 0u32;
    let mut rep_delta = 0i32;
    let mut non_summoned_count = 0u32;
    let mut defeated_summoned_flags = Vec::with_capacity(enemy_indices.len());
    let mut defeated_token_ids = Vec::with_capacity(enemy_indices.len());
    let mut defeated_factions = Vec::with_capacity(enemy_indices.len());
    let mut keepable_tokens = Vec::new();

    for &idx in enemy_indices {
        let enemy = &mut combat.enemies[idx];
        if enemy.is_defeated || enemy.is_volkare() {
            continue;
        }
        enemy.is_defeated = true;
        let instance_id = enemy.instance_id.clone();
        let is_summoned = enemy.is_summoned();
        if !is_summoned {
            non_summoned_count += 1;
            if let Some(token_id) = enemy.token_id() {
                defeated_token_ids.push(token_id.clone());
            }
            if let Some(def) = crate::combat_resolution::enemy_definition(enemy) {
                let mut enemy_fame = combat_enemy_defeat_fame(
                    enemy,
                    def,
                    scenario_config,
                    combat.fame_multiplier,
                );
                if let Some(ic) = combat.interactive_combat.as_mut() {
                    if enemy.instance_id == ic.target_enemy_instance_id
                        && ic.reveal_status == InteractiveCombatRevealStatus::Revealed
                        && ic.grants_fame_bonus()
                        && !ic.bonus_fame_settled
                    {
                        enemy_fame += 1;
                        ic.bonus_fame_settled = true;
                    }
                }
                base_fame += enemy_fame;
                if enemy.is_required_for_conquest && !enemy.is_volkare() {
                    garrison_base_fame += enemy_fame;
                }
                rep_delta += def.reputation_bonus.unwrap_or(0) as i32;
                rep_delta -= def.reputation_penalty.unwrap_or(0) as i32;
                if let Some(faction) = def.faction.filter(|_| !enemy.is_faction_leader()) {
                    defeated_factions.push(faction);
                }
                if record_keepable && !enemy.is_faction_leader() {
                    let pile_token_id = match &enemy.origin {
                        CombatEnemyOrigin::MapToken { token_id, .. }
                        | CombatEnemyOrigin::VolkareTroop { token_id }
                        | CombatEnemyOrigin::Pursuer { token_id, .. }
                        | CombatEnemyOrigin::Incantation { token_id, .. } => Some(token_id.clone()),
                        CombatEnemyOrigin::EncounterOnly { .. }
                        | CombatEnemyOrigin::Summoned { .. }
                        | CombatEnemyOrigin::SummonedReturned
                        | CombatEnemyOrigin::FactionLeader { .. }
                        | CombatEnemyOrigin::VolkarePersonal { .. } => None,
                    };
                    keepable_tokens.push(KeptEnemyToken {
                        enemy_id: enemy.enemy_id.clone(),
                        token_id: pile_token_id,
                        name: def.name.to_string(),
                        attack: def.attack,
                        attack_element: def.attack_element,
                        armor: def.armor,
                    });
                }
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

    // Ghostly Attacks grant zero Fame, reputation, keepable tokens, faction tokens, or defeat counts.
    if combat.combat_context == CombatContext::GhostlyAttack {
        return Ok(DefeatSettlement {
            total_fame_gained: 0,
            non_summoned_count,
            defeated_summoned_flags,
            faction_tokens_drawn: 0,
        });
    }

    let player = &mut state.players[player_idx];
    let bonus_fame = count_fame_per_enemy_bonus(
        &state.active_modifiers,
        &player.id,
        &defeated_summoned_flags,
    );
    let scout_bonus = consume_scout_fame_bonus(
        &mut state.active_modifiers,
        &player.id,
        &defeated_token_ids,
    );
    let (garrison_award_fame, next_garrison_raw) = crate::fame::garrison_fame_delta(
        combat.combat_context,
        prev_garrison_raw,
        garrison_base_fame,
    );
    let non_garrison_fame =
        base_fame.saturating_sub(garrison_base_fame) + bonus_fame + scout_bonus;
    let total_fame_to_award = non_garrison_fame + garrison_award_fame;
    let actual_fame_gained = crate::fame::award_fame_to_player(
        player,
        total_fame_to_award,
        crate::fame::fame_cap_for_seals(&state.magical_seals),
    );
    if actual_fame_gained > 0 {
        combat.fame_gained += actual_fame_gained;
    }
    state.combat_garrison_raw_fame = next_garrison_raw;
    if non_summoned_count > 0 {
        player.enemies_defeated_this_turn += non_summoned_count;
        combat.phase_defeats += non_summoned_count;
    }
    if !keepable_tokens.is_empty() {
        player.keepable_enemy_tokens.extend(keepable_tokens);
    }
    if rep_delta != 0 {
        player.reputation = (player.reputation as i32 + rep_delta).clamp(
            i32::from(mk_data::sites::MIN_REPUTATION),
            i32::from(mk_data::sites::MAX_REPUTATION),
        ) as i8;
    }

    let mut faction_tokens_drawn = 0u32;
    if crate::setup::are_faction_tokens_enabled(&state.scenario_config) {
        let player_id = state.players[player_idx].id.clone();
        for faction in defeated_factions {
            if let Some(token_id) =
                state.faction_tokens.draw_token(faction, &mut state.rng)
            {
                state.players[player_idx]
                    .faction_tokens
                    .push(OwnedFactionToken {
                        token_id: token_id.clone(),
                        acquired_this_turn: true,
                    });
                state.event_buffer.push(GameEvent::FactionTokenDrawn {
                    player_id: player_id.clone(),
                    token_id,
                    faction,
                });
                faction_tokens_drawn += 1;
            }
        }
    }

    Ok(DefeatSettlement {
        total_fame_gained: actual_fame_gained,
        non_summoned_count,
        defeated_summoned_flags,
        faction_tokens_drawn,
    })
}

/// Set an undo checkpoint when combat enemy settlement drew one or more hidden faction tokens.
pub(crate) fn maybe_checkpoint_faction_draw(
    undo_stack: Option<&mut crate::undo::UndoStack>,
    faction_tokens_drawn: u32,
) {
    if faction_tokens_drawn > 0 {
        if let Some(undo) = undo_stack {
            undo.set_checkpoint();
        }
    }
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

/// Consume matching `ScoutFameBonus` modifiers for `player_id` when matching non-summoned
/// enemy tokens are defeated, removing each matched modifier so it pays at most once.
fn consume_scout_fame_bonus(
    modifiers: &mut Vec<mk_types::modifier::ActiveModifier>,
    player_id: &PlayerId,
    defeated_token_ids: &[EnemyTokenId],
) -> u32 {
    use mk_types::modifier::ModifierEffect;

    if defeated_token_ids.is_empty() {
        return 0;
    }

    let mut total = 0u32;
    modifiers.retain(|m| {
        if !crate::modifiers::modifier_applies_to_player(m, player_id) {
            return true;
        }
        if let ModifierEffect::ScoutFameBonus { token_id, fame } = &m.effect {
            if defeated_token_ids.contains(token_id) {
                total += fame;
                return false;
            }
        }
        true
    });
    total
}

// =============================================================================
// Combat accumulator helpers
// =============================================================================

/// Whether `player_idx` has an active `AddSiegeToAttacks` modifier.
pub(crate) fn has_add_siege_to_attacks(state: &GameState, player_idx: usize) -> bool {
    let player_id = &state.players[player_idx].id;
    crate::modifiers::modifiers_for(
        &state.active_modifiers,
        crate::modifiers::ModifierTarget::Player(player_id),
    )
    .any(|m| matches!(m.effect, mk_types::modifier::ModifierEffect::AddSiegeToAttacks))
}

/// Whether `player_idx` has an active modifier that converts/mirrors Ranged attacks
/// into Siege attacks during `RangedSiege` (`AddSiegeToAttacks` or `BowAttackTransformation`).
pub(crate) fn has_ranged_to_siege_modifier(state: &GameState, player_idx: usize) -> bool {
    let player_id = &state.players[player_idx].id;
    crate::modifiers::modifiers_for(
        &state.active_modifiers,
        crate::modifiers::ModifierTarget::Player(player_id),
    )
    .any(|m| {
        matches!(
            m.effect,
            mk_types::modifier::ModifierEffect::AddSiegeToAttacks
                | mk_types::modifier::ModifierEffect::BowAttackTransformation
        )
    })
}

/// Whether the current combat phase allows melee attack additions (Attack, or
/// Ranged/Siege when `AddSiegeToAttacks` mirrors melee attacks to Siege).
pub(crate) fn phase_allows_melee_attack(state: &GameState, player_idx: usize) -> bool {
    match crate::pvp::combat_phase_for_state(state) {
        Some(CombatPhase::Attack) => true,
        Some(CombatPhase::RangedSiege) => has_add_siege_to_attacks(state, player_idx),
        _ => false,
    }
}

/// Whether `player_id` has an active `TransformAttacksColdFire` modifier.
pub(crate) fn has_transform_attacks_cold_fire(state: &GameState, player_id: &PlayerId) -> bool {
    crate::modifiers::modifiers_for(
        &state.active_modifiers,
        crate::modifiers::ModifierTarget::Player(player_id),
    )
    .any(|m| matches!(&m.effect, mk_types::modifier::ModifierEffect::TransformAttacksColdFire))
}

/// Combine a base attack/block element with an added element (Fire + Ice → ColdFire).
pub(crate) fn combine_elements(base: Element, added: Element) -> Element {
    match (base, added) {
        (Element::Fire, Element::Ice)
        | (Element::Ice, Element::Fire)
        | (Element::ColdFire, _)
        | (_, Element::ColdFire) => Element::ColdFire,
        (Element::Physical, other) | (other, Element::Physical) => other,
        (Element::Fire, Element::Fire) => Element::Fire,
        (Element::Ice, Element::Ice) => Element::Ice,
    }
}

/// Apply attack to accumulator, respecting `TransformAttacksColdFire`,
/// `PhysicalAttackSourceBonus` (*Vial of Toxin*), and `AddSiegeToAttacks` modifiers.
/// Returns the effective element applied.
pub(crate) fn apply_attack_with_modifiers(
    state: &mut GameState,
    player_idx: usize,
    amount: u32,
    combat_type: CombatType,
    element: Element,
) -> Element {
    let player_id = state.players[player_idx].id.clone();

    let has_coldfire_transform = has_transform_attacks_cold_fire(state, &player_id);
    let has_siege_add = has_add_siege_to_attacks(state, player_idx);

    let effective_element = if has_coldfire_transform {
        Element::ColdFire
    } else {
        element
    };

    // Vial of Toxin: one-shot bonus on the next single source of physical attack;
    // lost (and consumed) if the attack ceases to be physical.
    let mut total_amount = amount;
    if amount > 0 {
        let toxin_pos = state.active_modifiers.iter().position(|m| {
            crate::modifiers::modifier_applies_to_player(m, &player_id)
                && matches!(
                    m.effect,
                    mk_types::modifier::ModifierEffect::PhysicalAttackSourceBonus { .. }
                )
        });
        if let Some(pos) = toxin_pos {
            let removed = state.active_modifiers.remove(pos);
            if effective_element == Element::Physical {
                if let mk_types::modifier::ModifierEffect::PhysicalAttackSourceBonus {
                    melee_bonus,
                    ranged_bonus,
                    siege_bonus,
                } = removed.effect
                {
                    total_amount += match combat_type {
                        CombatType::Melee => melee_bonus,
                        CombatType::Ranged => ranged_bonus,
                        CombatType::Siege => siege_bonus,
                    };
                }
            }
        }
    }

    let acc = &mut state.players[player_idx].combat_accumulator.attack;
    if has_siege_add {
        // Eligible pools sum ranged+siege (or normal+ranged+siege in Attack/PvP Melee);
        // route directly into siege so AddSiegeToAttacks never double-counts.
        acc.siege += total_amount;
        add_to_elemental(&mut acc.siege_elements, effective_element, total_amount);
    } else {
        match combat_type {
            CombatType::Melee => {
                acc.normal += total_amount;
                add_to_elemental(&mut acc.normal_elements, effective_element, total_amount);
            }
            CombatType::Ranged => {
                acc.ranged += total_amount;
                add_to_elemental(&mut acc.ranged_elements, effective_element, total_amount);
            }
            CombatType::Siege => {
                acc.siege += total_amount;
                add_to_elemental(&mut acc.siege_elements, effective_element, total_amount);
            }
        }
    }

    effective_element
}

/// Remove all unconsumed `DeferredPending::AttackDefeatFame` trackers from `player`.
pub(crate) fn clear_attack_defeat_trackers(player: &mut PlayerState) {
    player
        .pending
        .deferred
        .retain(|d| !matches!(d, mk_types::pending::DeferredPending::AttackDefeatFame(_)));
}

/// Add `amount` to the appropriate element field of `ElementalValues`.
pub(crate) fn add_to_elemental(ev: &mut ElementalValues, element: Element, amount: u32) {
    match element {
        Element::Physical => ev.physical += amount,
        Element::Fire => ev.fire += amount,
        Element::Ice => ev.ice += amount,
        Element::ColdFire => ev.cold_fire += amount,
    }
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

    #[test]
    fn settle_defeated_enemies_scout_bonus_respects_player_scope_and_none_token_id() {
        use mk_types::modifier::{
            ActiveModifier, ModifierDuration, ModifierEffect, ModifierScope, ModifierSource,
        };

        const MOD_SCOUT_P0: &str = "scout_p0";
        const PLAYER_1: &str = "player_1";

        let mut state = setup_playing_game();
        let mut p1 = state.players[0].clone();
        p1.id = PlayerId::from(PLAYER_1);
        p1.hero = Hero::Tovak;
        state.players.push(p1);

        let token_1 = EnemyTokenId::from(format_enemy_token_id(ENEMY_PROWLERS, 1));
        execute_enter_combat(
            &mut state,
            0,
            &[token_1.clone(), token_1.clone()],
            false,
            None,
            Default::default(),
        )
        .unwrap();
        // Strip token identity from enemy 1 to exercise EncounterOnly { token_id: None }.
        state.combat.as_mut().unwrap().enemies[1].origin = CombatEnemyOrigin::default();
        state.players[0].fame = 0;
        state.players[1].fame = 0;

        let p0_id = state.players[0].id.clone();
        state.active_modifiers.push(ActiveModifier {
            id: ModifierId::from(MOD_SCOUT_P0),
            source: ModifierSource::Unit {
                unit_index: 0,
                player_id: p0_id.clone(),
            },
            duration: ModifierDuration::Turn,
            scope: ModifierScope::SelfScope,
            effect: ModifierEffect::ScoutFameBonus {
                token_id: token_1.clone(),
                fame: 2,
            },
            created_at_round: state.round,
            created_by_player_id: p0_id,
        });

        // Synthetic EncounterOnly { token_id: None } defeated by player 0 does not match or consume.
        let untagged = settle_defeated_enemies(&mut state, 0, &[1]).unwrap();
        assert_eq!(untagged.total_fame_gained, 2, "only base fame for untagged enemy");
        assert_eq!(state.active_modifiers.len(), 1);

        // Another player defeating player 0's peeked token does not receive or consume player 0's bonus.
        let by_other = settle_defeated_enemies(&mut state, 1, &[0]).unwrap();
        assert_eq!(by_other.total_fame_gained, 2, "only base fame for other player");
        assert_eq!(state.players[1].fame, 2);
        assert_eq!(
            state.active_modifiers.len(),
            1,
            "player 0's ScoutFameBonus must remain intact when another player defeats the token"
        );
    }

    #[test]
    fn apply_attack_with_modifiers_does_not_double_count_siege() {
        use mk_types::modifier::{
            ActiveModifier, ModifierDuration, ModifierEffect, ModifierScope, ModifierSource,
        };

        const MOD_ADD_SIEGE: &str = "add_siege";

        let mut state = setup_playing_game();
        let p0_id = state.players[0].id.clone();
        state.active_modifiers.push(ActiveModifier {
            id: ModifierId::from(MOD_ADD_SIEGE),
            source: ModifierSource::Unit {
                unit_index: 0,
                player_id: p0_id.clone(),
            },
            duration: ModifierDuration::Combat,
            scope: ModifierScope::SelfScope,
            effect: ModifierEffect::AddSiegeToAttacks,
            created_at_round: state.round,
            created_by_player_id: p0_id,
        });

        let effective =
            apply_attack_with_modifiers(&mut state, 0, 4, CombatType::Siege, Element::Fire);

        assert_eq!(effective, Element::Fire);
        let acc = &state.players[0].combat_accumulator.attack;
        assert_eq!(acc.siege, 4);
        assert_eq!(
            acc.siege_elements,
            ElementalValues {
                fire: 4,
                ..ElementalValues::default()
            }
        );
        assert_eq!(acc.ranged, 0);
        assert_eq!(acc.ranged_elements, ElementalValues::default());
        assert_eq!(acc.normal, 0);
        assert_eq!(acc.normal_elements, ElementalValues::default());

        apply_attack_with_modifiers(&mut state, 0, 2, CombatType::Melee, Element::Physical);
        apply_attack_with_modifiers(&mut state, 0, 3, CombatType::Ranged, Element::Ice);
        let acc = &state.players[0].combat_accumulator.attack;
        assert_eq!(acc.siege, 9);
        assert_eq!(
            acc.siege_elements,
            ElementalValues {
                physical: 2,
                fire: 4,
                ice: 3,
                cold_fire: 0,
            }
        );
        assert_eq!(acc.ranged, 0);
        assert_eq!(acc.ranged_elements, ElementalValues::default());
        assert_eq!(acc.normal, 0);
        assert_eq!(acc.normal_elements, ElementalValues::default());
    }
}
