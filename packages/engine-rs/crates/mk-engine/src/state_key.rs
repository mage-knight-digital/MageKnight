//! Canonical, equality-checked transposition keys for `mk-engine` search engines.
//!
//! Provides two exact-equality (`Eq + Hash + Clone`) state keys built on one
//! shared, compile-time-exhaustive [`KeyEncoder`]:
//! - [`CombatTranspositionKey`] (`combat_transposition_key`, `combat_transposition_key_with_root`):
//!   single-player (`players[0]`) combat DFS key that omits overworld-only fields
//!   and sorts `player.hand` when safe for combat DFS.
//! - [`TurnTranspositionKey`] (`turn_transposition_key`, `turn_transposition_key_with_root`):
//!   intra-turn MCTS / DAG search key that encodes all overworld and round-level
//!   fields and **always preserves exact `player.hand` order** so merged DAG nodes
//!   retain identical `LegalActionSet` action indices.

use std::collections::BTreeMap;

use mk_data::cards::{CARD_CIRCLET_OF_PROFICIENCY, CARD_SPACE_BENDING, CARD_STOUT_RESOLVE};
use mk_data::skills::{
    SKILL_ARYTHEA_POLARIZATION, SKILL_BRAEVALAR_REGENERATE, SKILL_KRANG_REGENERATE,
};
use mk_data::tactics::TACTIC_LONG_NIGHT;
use mk_types::enums::{
    BasicManaColor, CombatContext, CombatPhase, CombatType, Element, EnemyColor, Faction,
    GamePhase, Hero, ManaColor, MazePath, OverlayTileType, PredefinedTileTier, RampagingEnemyType,
    RoundPhase, SiteType, Team, Terrain, TileId, TimeOfDay, UnitState,
};
use mk_types::hex::{HexCoord, HexEdge};
use mk_types::modifier::{
    ActiveModifier, ModifierDuration, ModifierEffect, ModifierScope, ModifierSource, RuleOverride,
};
use mk_types::pending::{PendingQueue, SiteReward};
use mk_types::rng::RngState;
use mk_types::state::{
    AccumulatedAttack, BannerAttachment, CityState, CombatAccumulator, CombatEnemy,
    CombatEnemyOrigin, CombatState, CompletedCombat, Crystals, DummyPlayer, ElementalValues,
    EndTurnStage, EnemyTokenPiles, FactionEnemyPiles, FactionLeaderState, FactionTokenPiles,
    GameDecks, GameOffers, GameState, GhostlyAttackPhase, GhostlyAttackTrigger,
    GhostlyAttacksState, HexEnemy, HexState, InteractiveCombatRevealStatus, InteractiveCombatState,
    InteractiveSkillPayload, InteractiveSkillPlacement, KeptEnemyToken, LiberationEnemySpawn,
    LiberationSite, MagicalSeal, ManaSource, ManaToken, ManaTokenSource, MapState,
    MasterOfChaosState, MazeEntryState, MysteriousBoxState, MysteriousBoxUsage, OverlayTile,
    OwnedFactionToken, PendingGhostlyAttack, PendingVolkareTurn, PlayerFlags, PlayerState,
    PlayerUnit, PrecomputedDummyTurn, PursuingEnemy, ReturnedSourceOpening, RuinsToken,
    RuinsTokenPiles, Site, SkillCooldowns, SkillFlipState, SourceDie, StoredManaDie, TacticState,
    TileDeck, TilePlacement, TileSlot, VolkareArmyState, VolkareCampState, VolkareCombatOutcome,
    VolkareMovementMode, VolkareQuestState, VolkareState, VolkareTurnStepKind, WoundsReceived,
};

// =============================================================================
// Public key types
// =============================================================================

/// Sound, compact, equality-checked transposition key for single-player (`players[0]`) DFS.
///
/// Unlike `combat_resolution_cache_hash`, which hashes the complete serialized
/// `GameState` for exact action-replay caching, `CombatTranspositionKey` packs the
/// canonical combat-relevant state into a single compact `Box<[u8]>` buffer and
/// canonicalizes only field orderings that preserve all legal future actions,
/// scoring, and replay legality. Comparing keys checks exact byte equality (`Eq`)
/// rather than trusting a 64-bit hash alone.
///
/// Note: single-player `players[0]` scope matches `search_combat`; nonzero-player
/// and cooperative search are out of scope here.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct CombatTranspositionKey(Box<[u8]>);

impl CombatTranspositionKey {
    /// Byte length of the packed canonical key (useful for memory diagnostics).
    pub fn encoded_len(&self) -> usize {
        self.0.len()
    }
}

/// Sound, compact, equality-checked transposition key for intra-turn MCTS / search DAGs.
///
/// Encodes full overworld, round, post-combat (`completed_combat`), and combat state
/// while canonicalizing order-independent intra-turn collections (`play_area` when no
/// active pending, Time Bending, unflipped Long Night, or imminent round end makes
/// `play_area` order observable; unrestricted `pure_mana` when no active pending or
/// mana-order-sensitive skill is usable; `active_modifiers` minus ephemeral `ModifierId`
/// when order-independent; and cooldown/used sets) and omitting ephemeral counters
/// (`action_epoch`, `next_instance_counter`, `event_buffer`). Preserves `used_die_ids`
/// order because `EndTurn` rerolls dice and settles Source Opening choices in spend order.
///
/// **Exact `hand` order invariant:** `player.hand` is always encoded in exact
/// index order (never sorted), so commutative card plays (`Play A -> Play B` vs
/// `Play B -> Play A`) merge while guaranteeing 100% `LegalActionSet` index
/// alignment on merged DAG nodes.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct TurnTranspositionKey(Box<[u8]>);

impl TurnTranspositionKey {
    /// Byte length of the packed canonical key (useful for memory diagnostics).
    pub fn encoded_len(&self) -> usize {
        self.0.len()
    }
}

// =============================================================================
// Public constructors
// =============================================================================

/// Build a standalone sound DFS transposition key for a single-player combat `GameState`.
///
/// Unlike [`combat_transposition_key_with_root`], this encodes all shared piles
/// and rarely-mutated player fields directly, so keys produced from different states
/// or roots can be compared arbitrarily.
pub fn combat_transposition_key(state: &GameState) -> CombatTranspositionKey {
    build_combat_transposition_key(state, None)
}

/// Build a compact sound DFS transposition key relative to a fixed search `root`.
///
/// Shared piles (`enemy_tokens`, `decks`, `offers`, hex tokens) and rarely-mutated
/// player fields that still match `root` are elided to a 1-byte tag.
///
/// **Important:** Root-relative keys are comparable **only** when generated against
/// the same `root`. Callers comparing states across different roots (such as shared
/// enemy piles or decks) must use [`combat_transposition_key`] instead.
pub fn combat_transposition_key_with_root(
    state: &GameState,
    root: &GameState,
) -> CombatTranspositionKey {
    build_combat_transposition_key(state, Some(root))
}

/// Build a standalone sound transposition key for a full turn `GameState`.
///
/// Encodes all overworld, round, map, `scenario_config`, and combat fields directly
/// (without root elision) while preserving exact `player.hand` index order, so keys
/// produced from arbitrary games or scenario configurations can be compared safely.
pub fn turn_transposition_key(state: &GameState) -> TurnTranspositionKey {
    TurnTranspositionKey(encode_game_state(state, None, KeyMode::Turn))
}

/// Build a compact sound intra-turn transposition key relative to a fixed search `root`.
///
/// Unchanged map structures, shared piles, decks, offers, and rarely-mutated
/// fields matching `root` are elided to 1-byte tags, and immutable `scenario_config`
/// is omitted because `state` and `root` belong to the same game. Exact `player.hand`
/// order is always preserved so merged MCTS DAG nodes keep identical `LegalActionSet`
/// action indices.
///
/// **Important:** Root-relative keys are comparable **only** when generated against
/// the same `root` (and same immutable `scenario_config`). Callers comparing states
/// across different roots or scenario configurations must use
/// [`turn_transposition_key`] instead.
pub fn turn_transposition_key_with_root(
    state: &GameState,
    root: &GameState,
) -> TurnTranspositionKey {
    TurnTranspositionKey(encode_game_state(state, Some(root), KeyMode::Turn))
}

pub(crate) fn build_combat_transposition_key(
    state: &GameState,
    root: Option<&GameState>,
) -> CombatTranspositionKey {
    CombatTranspositionKey(encode_game_state(state, root, KeyMode::Combat))
}

// =============================================================================
// Shared KeyEncoder
// =============================================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum KeyMode {
    Combat,
    Turn,
}

struct KeyEncoder {
    buf: Vec<u8>,
}

impl KeyEncoder {
    fn new() -> Self {
        Self {
            buf: Vec::with_capacity(256),
        }
    }

    fn into_boxed_bytes(self) -> Box<[u8]> {
        self.buf.into_boxed_slice()
    }

    fn write_u8(&mut self, v: u8) {
        self.buf.push(v);
    }

    fn write_bool(&mut self, v: bool) {
        self.buf.push(u8::from(v));
    }

    fn write_i8(&mut self, v: i8) {
        self.buf.push(v as u8);
    }

    fn write_i32(&mut self, v: i32) {
        self.buf.extend_from_slice(&v.to_le_bytes());
    }

    fn write_u32(&mut self, v: u32) {
        self.write_u64(u64::from(v));
    }

    fn write_usize(&mut self, v: usize) {
        self.write_u64(v as u64);
    }

    fn write_u64(&mut self, mut v: u64) {
        loop {
            let byte = (v & 0x7f) as u8;
            v >>= 7;
            if v == 0 {
                self.buf.push(byte);
                break;
            }
            self.buf.push(byte | 0x80);
        }
    }

    fn write_bytes(&mut self, bytes: &[u8]) {
        self.write_usize(bytes.len());
        self.buf.extend_from_slice(bytes);
    }

    fn write_str(&mut self, s: &str) {
        self.write_bytes(s.as_bytes());
    }

    fn write_option<T, F>(&mut self, opt: &Option<T>, f: F)
    where
        F: FnOnce(&mut Self, &T),
    {
        match opt {
            None => self.write_u8(0),
            Some(val) => {
                self.write_u8(1);
                f(self, val);
            }
        }
    }

    fn write_option_json<T: serde::Serialize>(&mut self, opt: &Option<T>, label: &str) {
        match opt {
            None => self.write_u8(0),
            Some(val) => {
                self.write_u8(1);
                let bytes = serde_json::to_vec(val)
                    .unwrap_or_else(|e| panic!("{label} serialization must be infallible: {e}"));
                self.write_bytes(&bytes);
            }
        }
    }

    fn write_slice<T, F>(&mut self, items: &[T], mut f: F)
    where
        F: FnMut(&mut Self, &T),
    {
        self.write_usize(items.len());
        for item in items {
            f(self, item);
        }
    }

    fn write_if_changed<F>(&mut self, same_as_root: bool, f: F)
    where
        F: FnOnce(&mut Self),
    {
        if same_as_root {
            self.write_u8(0);
        } else {
            self.write_u8(1);
            f(self);
        }
    }

    fn write_mana_color(&mut self, c: ManaColor) {
        self.write_u8(match c {
            ManaColor::Red => 0,
            ManaColor::Blue => 1,
            ManaColor::Green => 2,
            ManaColor::White => 3,
            ManaColor::Gold => 4,
            ManaColor::Black => 5,
        });
    }

    fn write_basic_mana_color(&mut self, c: BasicManaColor) {
        self.write_u8(match c {
            BasicManaColor::Red => 0,
            BasicManaColor::Blue => 1,
            BasicManaColor::Green => 2,
            BasicManaColor::White => 3,
        });
    }

    fn write_element(&mut self, e: Element) {
        self.write_u8(match e {
            Element::Physical => 0,
            Element::Fire => 1,
            Element::Ice => 2,
            Element::ColdFire => 3,
        });
    }

    fn write_enemy_color(&mut self, c: EnemyColor) {
        self.write_u8(match c {
            EnemyColor::Green => 0,
            EnemyColor::Red => 1,
            EnemyColor::Brown => 2,
            EnemyColor::Violet => 3,
            EnemyColor::Gray => 4,
            EnemyColor::White => 5,
        });
    }

    fn write_faction(&mut self, f: Faction) {
        self.write_u8(match f {
            Faction::Elementalist => 0,
            Faction::DarkCrusaders => 1,
        });
    }

    fn write_game_phase(&mut self, p: GamePhase) {
        self.write_u8(match p {
            GamePhase::Setup => 0,
            GamePhase::Round => 1,
            GamePhase::End => 2,
        });
    }

    fn write_round_phase(&mut self, rp: RoundPhase) {
        self.write_u8(match rp {
            RoundPhase::TacticsSelection => 0,
            RoundPhase::TacticRemoval => 1,
            RoundPhase::PlayerTurns => 2,
        });
    }

    fn write_hero(&mut self, h: Hero) {
        self.write_u8(match h {
            Hero::Arythea => 0,
            Hero::Tovak => 1,
            Hero::Goldyx => 2,
            Hero::Norowas => 3,
            Hero::Wolfhawk => 4,
            Hero::Krang => 5,
            Hero::Braevalar => 6,
        });
    }

    fn write_team(&mut self, t: Team) {
        self.write_u8(match t {
            Team::TeamA => 0,
            Team::TeamB => 1,
        });
    }

    fn write_terrain(&mut self, t: Terrain) {
        self.write_u8(match t {
            Terrain::Plains => 0,
            Terrain::Hills => 1,
            Terrain::Forest => 2,
            Terrain::Wasteland => 3,
            Terrain::Desert => 4,
            Terrain::Swamp => 5,
            Terrain::Lake => 6,
            Terrain::Mountain => 7,
            Terrain::Ocean => 8,
        });
    }

    fn write_site_type(&mut self, st: SiteType) {
        self.write_u8(match st {
            SiteType::Village => 0,
            SiteType::Monastery => 1,
            SiteType::MagicalGlade => 2,
            SiteType::Keep => 3,
            SiteType::MageTower => 4,
            SiteType::AncientRuins => 5,
            SiteType::Dungeon => 6,
            SiteType::Tomb => 7,
            SiteType::MonsterDen => 8,
            SiteType::SpawningGrounds => 9,
            SiteType::Mine => 10,
            SiteType::DeepMine => 11,
            SiteType::Portal => 12,
            SiteType::City => 13,
            SiteType::Maze => 14,
            SiteType::Labyrinth => 15,
            SiteType::RefugeeCamp => 16,
            SiteType::VolkaresCamp => 17,
            SiteType::HiddenValley => 18,
            SiteType::Necropolis => 19,
            SiteType::Graveyard => 20,
        });
    }

    fn write_tile_id(&mut self, id: TileId) {
        self.write_u8(match id {
            TileId::StartingA => 0,
            TileId::StartingB => 1,
            TileId::Countryside1 => 2,
            TileId::Countryside2 => 3,
            TileId::Countryside3 => 4,
            TileId::Countryside4 => 5,
            TileId::Countryside5 => 6,
            TileId::Countryside6 => 7,
            TileId::Countryside7 => 8,
            TileId::Countryside8 => 9,
            TileId::Countryside9 => 10,
            TileId::Countryside10 => 11,
            TileId::Countryside11 => 12,
            TileId::Countryside12 => 13,
            TileId::Countryside13 => 14,
            TileId::Countryside14 => 15,
            TileId::Core1 => 16,
            TileId::Core2 => 17,
            TileId::Core3 => 18,
            TileId::Core4 => 19,
            TileId::Core5GreenCity => 20,
            TileId::Core6BlueCity => 21,
            TileId::Core7WhiteCity => 22,
            TileId::Core8RedCity => 23,
            TileId::Core9 => 24,
            TileId::Core10 => 25,
            TileId::CoreVolkare => 26,
        });
    }

    fn write_rampaging_type(&mut self, r: RampagingEnemyType) {
        self.write_u8(match r {
            RampagingEnemyType::OrcMarauder => 0,
            RampagingEnemyType::Draconum => 1,
        });
    }

    fn write_predefined_tile_tier(&mut self, tier: PredefinedTileTier) {
        self.write_u8(match tier {
            PredefinedTileTier::Countryside => 0,
            PredefinedTileTier::Core => 1,
        });
    }

    fn write_overlay_tile_type(&mut self, ot: OverlayTileType) {
        self.write_u8(match ot {
            OverlayTileType::HiddenValley => 0,
            OverlayTileType::Necropolis => 1,
            OverlayTileType::Graveyard => 2,
        });
    }

    fn write_maze_path(&mut self, p: MazePath) {
        self.write_u8(match p {
            MazePath::Short => 0,
            MazePath::Medium => 1,
            MazePath::Long => 2,
        });
    }

    fn write_hex_coord(&mut self, h: HexCoord) {
        self.write_i32(h.q);
        self.write_i32(h.r);
    }

    fn write_hex_edge(&mut self, edge: HexEdge) {
        let HexEdge { a, b } = edge;
        self.write_hex_coord(a);
        self.write_hex_coord(b);
    }

    fn write_crystals(&mut self, c: Crystals) {
        let Crystals {
            red,
            blue,
            green,
            white,
        } = c;
        self.write_u8(red);
        self.write_u8(blue);
        self.write_u8(green);
        self.write_u8(white);
    }

    fn write_elemental_values(&mut self, ev: &ElementalValues) {
        let ElementalValues {
            physical,
            fire,
            ice,
            cold_fire,
        } = *ev;
        self.write_u32(physical);
        self.write_u32(fire);
        self.write_u32(ice);
        self.write_u32(cold_fire);
    }

    fn write_accumulated_attack(&mut self, atk: &AccumulatedAttack) {
        let AccumulatedAttack {
            normal,
            ranged,
            siege,
            normal_elements,
            ranged_elements,
            siege_elements,
        } = atk;
        self.write_u32(*normal);
        self.write_u32(*ranged);
        self.write_u32(*siege);
        self.write_elemental_values(normal_elements);
        self.write_elemental_values(ranged_elements);
        self.write_elemental_values(siege_elements);
    }

    fn write_mana_token(&mut self, token: &ManaToken) {
        let ManaToken {
            color,
            source,
            cannot_power_spells,
        } = *token;
        self.write_mana_color(color);
        self.write_u8(match source {
            ManaTokenSource::Die => 0,
            ManaTokenSource::Crystal => 1,
            ManaTokenSource::Effect => 2,
            ManaTokenSource::Immediate => 3,
        });
        self.write_bool(cannot_power_spells);
    }

    fn write_unit(&mut self, unit: &PlayerUnit) {
        let PlayerUnit {
            instance_id,
            unit_id,
            level,
            state,
            wounded,
            poisoned,
            used_resistance_this_combat,
            used_ability_indices,
            mana_token,
        } = unit;
        self.write_str(instance_id.as_str());
        self.write_str(unit_id.as_str());
        self.write_u8(*level);
        self.write_u8(match state {
            UnitState::Ready => 0,
            UnitState::Spent => 1,
        });
        self.write_bool(*wounded);
        self.write_bool(*poisoned);
        self.write_bool(*used_resistance_this_combat);
        let sorted_abilities = sorted_unstable_copy(used_ability_indices);
        self.write_slice(&sorted_abilities, |e, idx| e.write_u32(*idx));
        self.write_option(mana_token, |e, tok| e.write_mana_token(tok));
    }

    fn write_hex_enemy(&mut self, he: &HexEnemy) {
        let HexEnemy {
            token_id,
            color,
            is_revealed,
        } = he;
        self.write_str(token_id.as_str());
        self.write_enemy_color(*color);
        self.write_bool(*is_revealed);
    }

    fn write_enemy(&mut self, enemy: &CombatEnemy) {
        let CombatEnemy {
            instance_id,
            enemy_id,
            is_blocked,
            is_defeated,
            damage_assigned,
            is_required_for_conquest,
            summoned_by_instance_id,
            is_summoner_hidden,
            attacks_blocked,
            attacks_damage_assigned,
            attacks_cancelled,
            origin,
        } = enemy;
        self.write_str(instance_id.as_str());
        self.write_str(enemy_id.as_str());
        self.write_bool(*is_blocked);
        self.write_bool(*is_defeated);
        self.write_bool(*damage_assigned);
        self.write_bool(*is_required_for_conquest);
        self.write_option(summoned_by_instance_id, |e, id| e.write_str(id.as_str()));
        self.write_bool(*is_summoner_hidden);
        self.write_slice(attacks_blocked, |e, b| e.write_bool(*b));
        self.write_slice(attacks_damage_assigned, |e, b| e.write_bool(*b));
        self.write_slice(attacks_cancelled, |e, b| e.write_bool(*b));
        match origin {
            CombatEnemyOrigin::MapToken {
                hex_coord,
                token_id,
            } => {
                self.write_u8(0);
                self.write_hex_coord(*hex_coord);
                self.write_str(token_id.as_str());
            }
            CombatEnemyOrigin::Summoned { token_id, color } => {
                self.write_u8(1);
                self.write_str(token_id.as_str());
                self.write_enemy_color(*color);
            }
            CombatEnemyOrigin::SummonedReturned => self.write_u8(2),
            CombatEnemyOrigin::EncounterOnly { token_id } => {
                self.write_u8(3);
                self.write_option(token_id, |e, id| e.write_str(id.as_str()));
            }
            CombatEnemyOrigin::VolkareTroop { token_id } => {
                self.write_u8(4);
                self.write_str(token_id.as_str());
            }
            CombatEnemyOrigin::VolkarePersonal { die_color } => {
                self.write_u8(5);
                self.write_mana_color(*die_color);
            }
            CombatEnemyOrigin::Pursuer {
                pursuer_id,
                token_id,
                color,
            } => {
                self.write_u8(6);
                self.write_u64(*pursuer_id);
                self.write_str(token_id.as_str());
                self.write_enemy_color(*color);
            }
            CombatEnemyOrigin::FactionLeader {
                faction,
                level,
                hex_coord,
            } => {
                self.write_u8(7);
                self.write_str(mk_data::faction_leaders::leader_id_for_faction(*faction));
                self.write_u8(*level);
                self.write_option(hex_coord, |e, coord| e.write_hex_coord(*coord));
            }
            CombatEnemyOrigin::Incantation { token_id, color } => {
                self.write_u8(8);
                self.write_str(token_id.as_str());
                self.write_enemy_color(*color);
            }
        }
    }

    fn write_source_die(&mut self, die: &SourceDie) {
        let SourceDie {
            id,
            color,
            is_depleted,
            taken_by_player_id,
        } = die;
        self.write_str(id.as_str());
        self.write_mana_color(*color);
        self.write_bool(*is_depleted);
        self.write_option(taken_by_player_id, |e, pid| e.write_str(pid.as_str()));
    }

    fn write_enemy_token_piles(&mut self, piles: &EnemyTokenPiles) {
        let EnemyTokenPiles {
            green_draw,
            green_discard,
            red_draw,
            red_discard,
            brown_draw,
            brown_discard,
            violet_draw,
            violet_discard,
            gray_draw,
            gray_discard,
            white_draw,
            white_discard,
            faction_piles,
        } = piles;
        for list in [
            green_draw,
            green_discard,
            red_draw,
            red_discard,
            brown_draw,
            brown_discard,
            violet_draw,
            violet_discard,
            gray_draw,
            gray_discard,
            white_draw,
            white_discard,
        ] {
            self.write_slice(list, |e, id| e.write_str(id.as_str()));
        }
        self.write_usize(faction_piles.len());
        for (&faction, fp) in faction_piles {
            self.write_faction(faction);
            let FactionEnemyPiles {
                green_draw,
                green_discard,
                brown_draw,
                brown_discard,
                red_draw,
                red_discard,
            } = fp;
            for list in [
                green_draw,
                green_discard,
                brown_draw,
                brown_discard,
                red_draw,
                red_discard,
            ] {
                self.write_slice(list, |e, id| e.write_str(id.as_str()));
            }
        }
    }

    fn write_faction_token_piles(&mut self, piles: &FactionTokenPiles) {
        let FactionTokenPiles {
            elementalist_draw,
            elementalist_discard,
            dark_crusaders_draw,
            dark_crusaders_discard,
        } = piles;
        for list in [
            elementalist_draw,
            elementalist_discard,
            dark_crusaders_draw,
            dark_crusaders_discard,
        ] {
            self.write_slice(list, |e, id| e.write_str(id.as_str()));
        }
    }

    fn write_game_decks(&mut self, decks: &GameDecks) {
        let GameDecks {
            spell_deck,
            advanced_action_deck,
            artifact_deck,
            artifact_deck_initialized,
            unit_deck,
            elite_unit_deck,
        } = decks;
        self.write_slice(spell_deck, |e, id| e.write_str(id.as_str()));
        self.write_slice(advanced_action_deck, |e, id| e.write_str(id.as_str()));
        self.write_bool(*artifact_deck_initialized);
        self.write_slice(artifact_deck, |e, id| e.write_str(id.as_str()));
        self.write_slice(unit_deck, |e, id| e.write_str(id.as_str()));
        self.write_slice(elite_unit_deck, |e, id| e.write_str(id.as_str()));
    }

    fn write_game_offers(&mut self, offers: &GameOffers) {
        let GameOffers {
            spells,
            advanced_actions,
            units,
            artifacts,
            common_skills,
            monastery_advanced_actions,
        } = offers;
        self.write_slice(spells, |e, id| e.write_str(id.as_str()));
        self.write_slice(advanced_actions, |e, id| e.write_str(id.as_str()));
        self.write_slice(units, |e, id| e.write_str(id.as_str()));
        self.write_slice(artifacts, |e, id| e.write_str(id.as_str()));
        self.write_slice(common_skills, |e, id| e.write_str(id.as_str()));
        self.write_slice(monastery_advanced_actions, |e, id| e.write_str(id.as_str()));
    }

    fn write_ruins_token_piles(&mut self, piles: &RuinsTokenPiles) {
        let RuinsTokenPiles { draw, discard } = piles;
        self.write_slice(draw, |e, id| e.write_str(id.as_str()));
        self.write_slice(discard, |e, id| e.write_str(id.as_str()));
    }

    fn write_site(&mut self, site: &Site) {
        let Site {
            site_type,
            owner,
            is_conquered,
            is_burned,
            is_secret,
            city_color,
            mine_color,
            deep_mine_colors,
        } = site;
        self.write_site_type(*site_type);
        self.write_option(owner, |e, pid| e.write_str(pid.as_str()));
        self.write_bool(*is_conquered);
        self.write_bool(*is_burned);
        self.write_bool(*is_secret);
        self.write_option(city_color, |e, c| e.write_basic_mana_color(*c));
        self.write_option(mine_color, |e, c| e.write_basic_mana_color(*c));
        self.write_option(deep_mine_colors, |e, colors| {
            e.write_slice(colors, |e, c| e.write_basic_mana_color(*c));
        });
    }

    fn write_hex_state_full(&mut self, hex: &HexState) {
        let HexState {
            coord,
            terrain,
            tile_id,
            site,
            rampaging_enemies,
            enemies,
            ruins_token,
            shield_tokens,
        } = hex;
        self.write_hex_coord(*coord);
        self.write_terrain(*terrain);
        self.write_tile_id(*tile_id);
        self.write_option(site, |e, s| e.write_site(s));
        self.write_slice(rampaging_enemies, |e, r| e.write_rampaging_type(*r));
        self.write_slice(enemies, |e, he| e.write_hex_enemy(he));
        self.write_option(ruins_token, |e, r| {
            let RuinsToken {
                token_id,
                is_revealed,
            } = r;
            e.write_str(token_id.as_str());
            e.write_bool(*is_revealed);
        });
        self.write_slice(shield_tokens, |e, pid| e.write_str(pid.as_str()));
    }

    fn write_tile_placement(&mut self, tp: &TilePlacement) {
        let TilePlacement {
            tile_id,
            center_coord,
            revealed,
            rotation,
            revealed_by,
        } = tp;
        self.write_tile_id(*tile_id);
        self.write_hex_coord(*center_coord);
        self.write_bool(*revealed);
        self.write_u8(*rotation);
        self.write_option(revealed_by, |e, pid| e.write_str(pid.as_str()));
    }

    fn write_tile_deck(&mut self, deck: &TileDeck) {
        let TileDeck {
            countryside,
            core,
            city_colors,
        } = deck;
        self.write_slice(countryside, |e, id| e.write_tile_id(*id));
        self.write_slice(core, |e, id| e.write_tile_id(*id));
        self.write_slice(city_colors, |e, c| e.write_basic_mana_color(*c));
    }

    fn write_tile_slot(&mut self, slot: &TileSlot) {
        let TileSlot {
            coord,
            row,
            column,
            filled,
            slot_tier,
        } = slot;
        self.write_hex_coord(*coord);
        self.write_u32(*row);
        self.write_i32(*column);
        self.write_bool(*filled);
        self.write_option(slot_tier, |e, tier| e.write_predefined_tile_tier(*tier));
    }

    fn write_site_reward(&mut self, reward: &SiteReward) {
        match reward {
            SiteReward::Spell { count } => {
                self.write_u8(0);
                self.write_u32(*count);
            }
            SiteReward::Artifact { count } => {
                self.write_u8(1);
                self.write_u32(*count);
            }
            SiteReward::CrystalRoll { count } => {
                self.write_u8(2);
                self.write_u32(*count);
            }
            SiteReward::CrystalChoice { count } => {
                self.write_u8(3);
                self.write_u32(*count);
            }
            SiteReward::AdvancedAction { count } => {
                self.write_u8(4);
                self.write_u32(*count);
            }
            SiteReward::Fame { amount } => {
                self.write_u8(5);
                self.write_u32(*amount);
            }
            SiteReward::Unit => self.write_u8(6),
            SiteReward::Compound { rewards } => {
                self.write_u8(7);
                self.write_slice(rewards, |e, r| e.write_site_reward(r));
            }
            SiteReward::DungeonRoll => self.write_u8(8),
            SiteReward::AllBasicCrystals => self.write_u8(9),
        }
    }

    fn write_liberation_site(&mut self, ls: &LiberationSite) {
        let LiberationSite {
            coord,
            site_type,
            is_liberated,
            liberated_by,
            pending_spawns,
            reward,
            reputation_bonus,
            shield_on_liberate,
            requires_sealing,
            sealed_by,
        } = ls;
        self.write_hex_coord(*coord);
        self.write_site_type(*site_type);
        self.write_bool(*is_liberated);
        self.write_option(liberated_by, |e, pid| e.write_str(pid.as_str()));
        self.write_slice(pending_spawns, |e, sp| {
            let LiberationEnemySpawn {
                color,
                faction,
                count,
                is_revealed,
            } = sp;
            e.write_enemy_color(*color);
            e.write_option(faction, |e, f| e.write_faction(*f));
            e.write_u8(*count);
            e.write_bool(*is_revealed);
        });
        self.write_option(reward, |e, r| e.write_site_reward(r));
        self.write_i8(*reputation_bonus);
        self.write_bool(*shield_on_liberate);
        self.write_bool(*requires_sealing);
        self.write_option(sealed_by, |e, pid| e.write_str(pid.as_str()));
    }

    fn write_city_state(&mut self, city: &CityState) {
        let CityState {
            color,
            garrison,
            level,
            secondary_color,
            partner_coord,
        } = city;
        self.write_basic_mana_color(*color);
        self.write_slice(garrison, |e, eid| e.write_str(eid.as_str()));
        self.write_u32(*level);
        self.write_option(secondary_color, |e, c| e.write_basic_mana_color(*c));
        self.write_option(partner_coord, |e, h| e.write_hex_coord(*h));
    }

    fn write_pursuing_enemy(&mut self, p: &PursuingEnemy) {
        let PursuingEnemy {
            id,
            token_id,
            enemy_id,
            color,
            target_player_id,
            coord,
            is_flipped,
            rampaging_type,
            from_setup_tile,
        } = p;
        self.write_u64(*id);
        self.write_str(token_id.as_str());
        self.write_str(enemy_id.as_str());
        self.write_enemy_color(*color);
        self.write_str(target_player_id.as_str());
        self.write_hex_coord(*coord);
        self.write_bool(*is_flipped);
        self.write_option(rampaging_type, |e, rt| e.write_rampaging_type(*rt));
        self.write_bool(*from_setup_tile);
    }

    fn write_volkare_state(&mut self, v: &VolkareState) {
        let VolkareState {
            position,
            movement_mode,
            mana_die,
            selected_tactic,
            round_order_token_flipped,
            is_defeated,
            army,
            deed_deck,
            deed_discard,
            indecisive_unit_marks,
            extra_hero_skills,
            slowdown_kills,
            pending_turn,
        } = v;
        self.write_option(position, |e, h| e.write_hex_coord(*h));
        self.write_u8(match movement_mode {
            VolkareMovementMode::Static => 0,
            VolkareMovementMode::Moving => 1,
        });
        self.write_mana_color(*mana_die);
        self.write_option(selected_tactic, |e, t| e.write_str(t.as_str()));
        self.write_bool(*round_order_token_flipped);
        self.write_bool(*is_defeated);
        self.write_option(army, |e, a| {
            let VolkareArmyState { level, tokens } = a;
            e.write_u32(*level);
            e.write_slice(tokens, |e, he| e.write_hex_enemy(he));
        });
        self.write_slice(deed_deck, |e, c| e.write_str(c.as_str()));
        self.write_slice(deed_discard, |e, c| e.write_str(c.as_str()));
        self.write_slice(indecisive_unit_marks, |e, mark| {
            e.write_option(mark, |e, c| e.write_mana_color(*c));
        });
        self.write_slice(extra_hero_skills, |e, s| e.write_str(s.as_str()));
        self.write_u32(*slowdown_kills);
        self.write_option(pending_turn, |e, pt| {
            let PendingVolkareTurn {
                card_action,
                steps_remaining,
                came_from,
                ended_on_target_hex,
                return_to_origin_after_combat,
                is_phase3_city_defense,
                target_player_idx,
            } = pt;
            match card_action {
                VolkareTurnStepKind::Move { color } => {
                    e.write_u8(0);
                    e.write_basic_mana_color(*color);
                }
                VolkareTurnStepKind::RedAction => e.write_u8(1),
                VolkareTurnStepKind::RedSpell => e.write_u8(2),
            }
            e.write_u8(*steps_remaining);
            e.write_option(came_from, |e, h| e.write_hex_coord(*h));
            e.write_bool(*ended_on_target_hex);
            e.write_option(return_to_origin_after_combat, |e, h| e.write_hex_coord(*h));
            e.write_bool(*is_phase3_city_defense);
            e.write_option(target_player_idx, |e, idx| e.write_usize(*idx));
        });
    }

    fn write_volkare_camp(&mut self, vc: &VolkareCampState) {
        let VolkareCampState {
            coord,
            level,
            is_conquered,
            pursued_hexes,
        } = vc;
        self.write_hex_coord(*coord);
        self.write_u32(*level);
        self.write_bool(*is_conquered);
        self.write_usize(pursued_hexes.len());
        for (hex_key, pid) in pursued_hexes {
            self.write_str(hex_key);
            self.write_str(pid.as_str());
        }
    }

    fn write_volkare_quest(&mut self, vq: &VolkareQuestState) {
        let VolkareQuestState {
            portal_coord,
            volkare_won,
        } = vq;
        self.write_hex_coord(*portal_coord);
        self.write_bool(*volkare_won);
    }

    fn write_dummy_player(&mut self, dp: &DummyPlayer) {
        let DummyPlayer {
            hero,
            deck,
            discard,
            crystals,
            precomputed_turns,
            current_turn_index,
        } = dp;
        self.write_hero(*hero);
        self.write_slice(deck, |e, c| e.write_str(c.as_str()));
        self.write_slice(discard, |e, c| e.write_str(c.as_str()));
        self.write_usize(crystals.len());
        for (&color, &count) in crystals {
            self.write_basic_mana_color(color);
            self.write_u32(count);
        }
        self.write_slice(precomputed_turns, |e, turn| {
            let PrecomputedDummyTurn {
                cards_flipped,
                bonus_flipped,
                matched_color,
                deck_remaining_after,
            } = turn;
            e.write_u32(*cards_flipped);
            e.write_u32(*bonus_flipped);
            e.write_option(matched_color, |e, c| e.write_basic_mana_color(*c));
            e.write_usize(*deck_remaining_after);
        });
        self.write_usize(*current_turn_index);
    }

    fn write_ghostly_attacks_state(&mut self, ga: &GhostlyAttacksState) {
        let GhostlyAttacksState {
            brown_token,
            red_token,
            pending_turn_triggers,
            queued_attacks,
        } = ga;
        self.write_option(brown_token, |e, id| e.write_str(id.as_str()));
        self.write_option(red_token, |e, id| e.write_str(id.as_str()));
        self.write_usize(pending_turn_triggers.len());
        for (&player_idx, &trigger) in pending_turn_triggers {
            self.write_usize(player_idx);
            self.write_u8(match trigger {
                GhostlyAttackTrigger::Brown => 0,
                GhostlyAttackTrigger::Red => 1,
                GhostlyAttackTrigger::Both => 2,
            });
        }
        self.write_usize(queued_attacks.len());
        for (&player_idx, tokens) in queued_attacks {
            self.write_usize(player_idx);
            self.write_slice(tokens, |e, id| e.write_str(id.as_str()));
        }
    }

    fn write_pending_ghostly_attack_full(&mut self, pga: &PendingGhostlyAttack) {
        let PendingGhostlyAttack {
            target_player_idx,
            token_ids,
            phase,
            turn_slot_initialized,
            stashed_turn_start_pending,
        } = pga;
        self.write_usize(*target_player_idx);
        self.write_slice(token_ids, |e, id| e.write_str(id.as_str()));
        self.write_u8(match phase {
            GhostlyAttackPhase::AwaitingResponse => 0,
            GhostlyAttackPhase::InLimitedCombat => 1,
            GhostlyAttackPhase::InFullTurn => 2,
        });
        self.write_bool(*turn_slot_initialized);
        self.write_option_json(stashed_turn_start_pending, "PendingGhostlyAttack stashed pending");
    }

    fn write_completed_combat(&mut self, cc: &CompletedCombat) {
        let CompletedCombat {
            victory,
            enemies_defeated,
            fame_gained,
            wounds_taken,
            knocked_out,
            volkare_outcome,
        } = cc;
        self.write_bool(*victory);
        self.write_u32(*enemies_defeated);
        self.write_u32(*fame_gained);
        self.write_u32(*wounds_taken);
        self.write_bool(*knocked_out);
        self.write_option(volkare_outcome, |e, vo| {
            let VolkareCombatOutcome {
                troops_defeated,
                all_troops_in_combat_defeated,
                volkare_army_defeated,
            } = vo;
            e.write_slice(troops_defeated, |e, (token_id, color)| {
                e.write_str(token_id.as_str());
                e.write_enemy_color(*color);
            });
            e.write_bool(*all_troops_in_combat_defeated);
            e.write_bool(*volkare_army_defeated);
        });
    }
}

// =============================================================================
// Modifiers & canonical sorting helpers
// =============================================================================

#[derive(serde::Serialize)]
struct CanonicalModifierPayload<'a> {
    source: &'a ModifierSource,
    duration: ModifierDuration,
    scope: &'a ModifierScope,
    effect: &'a ModifierEffect,
    created_at_round: u32,
    created_by_player_id: &'a mk_types::ids::PlayerId,
}

fn sorted_clone<T: Clone + Ord>(items: &[T]) -> Vec<T> {
    let mut out = items.to_vec();
    out.sort();
    out
}

fn sorted_unstable_copy<T: Copy + Ord>(items: &[T]) -> Vec<T> {
    let mut out = items.to_vec();
    out.sort_unstable();
    out
}

fn sorted_faction_tokens(tokens: &[OwnedFactionToken]) -> Vec<&OwnedFactionToken> {
    let mut sorted: Vec<_> = tokens.iter().collect();
    sorted.sort_by(|a, b| {
        a.token_id
            .cmp(&b.token_id)
            .then(a.acquired_this_turn.cmp(&b.acquired_this_turn))
    });
    sorted
}

fn faction_tokens_canonical_eq(left: &[OwnedFactionToken], right: &[OwnedFactionToken]) -> bool {
    if left.len() != right.len() {
        return false;
    }
    if left == right {
        return true;
    }
    left.len() > 1 && sorted_faction_tokens(left) == sorted_faction_tokens(right)
}

fn encode_modifiers(enc: &mut KeyEncoder, modifiers: &[ActiveModifier]) {
    if modifiers.is_empty() {
        enc.write_usize(0);
        return;
    }

    let mut movement_bonus_count = 0usize;
    let mut attack_block_bonus_count = 0usize;
    let mut soul_harvester_count = 0usize;
    let mut burning_shield_count = 0usize;
    let mut dueling_count = 0usize;
    let mut attack_conversion_count = 0usize;
    let mut hero_damage_reduction_count = 0usize;
    let mut faction_token_mod_count = 0usize;
    let mut shapeshift_count = 0usize;
    let mut golden_grail_count = 0usize;
    let mut rush_of_adrenaline_count = 0usize;
    let mut influence_to_block_count = 0usize;
    let mut sideways_value_count = 0usize;
    let mut savage_harvesting_count = 0usize;
    let mut encoded = Vec::with_capacity(modifiers.len());

    for modifier in modifiers {
        let ActiveModifier {
            // Synthetic monotonic ID minted from `next_instance_counter`; stripped so
            // permutation-equivalent modifier creation orders share a transposition key.
            id: _,
            source,
            duration,
            scope,
            effect,
            created_at_round,
            created_by_player_id,
        } = modifier;

        match effect {
            ModifierEffect::MovementCardBonus { .. } => movement_bonus_count += 1,
            ModifierEffect::AttackBlockCardBonus { .. } => attack_block_bonus_count += 1,
            ModifierEffect::SoulHarvesterCrystalTracking { .. } => soul_harvester_count += 1,
            ModifierEffect::BurningShieldActive { .. } => burning_shield_count += 1,
            ModifierEffect::DuelingTarget { .. } => dueling_count += 1,
            ModifierEffect::ConvertAttackElement { .. } => attack_conversion_count += 1,
            ModifierEffect::HeroDamageReduction { .. } => hero_damage_reduction_count += 1,
            ModifierEffect::ShapeshiftActive { .. } => shapeshift_count += 1,
            ModifierEffect::GoldenGrailFameTracking { .. } => golden_grail_count += 1,
            ModifierEffect::RushOfAdrenalineActive { .. } => rush_of_adrenaline_count += 1,
            ModifierEffect::InfluenceToBlockConversion { .. } => influence_to_block_count += 1,
            ModifierEffect::SidewaysValue { .. } => sideways_value_count += 1,
            ModifierEffect::SavageHarvesting { .. } => savage_harvesting_count += 1,
            ModifierEffect::SingleCardElement { .. }
            | ModifierEffect::SingleCardRanged
            | ModifierEffect::PhysicalAttackSourceBonus { .. }
            | ModifierEffect::IgnoreNextWound => faction_token_mod_count += 1,
            _ => {}
        }

        let payload = CanonicalModifierPayload {
            source,
            duration: *duration,
            scope,
            effect,
            created_at_round: *created_at_round,
            created_by_player_id,
        };
        encoded.push(
            serde_json::to_vec(&payload)
                .expect("ActiveModifier payload serialization must be infallible"),
        );
    }

    // One-shot/tracking modifiers, sequential element conversions, first-seen Block
    // conversion enumeration (`InfluenceToBlockConversion`), and first-winner tie-breaks
    // (`SidewaysValue`) are order-sensitive when multiple modifiers of the same kind coexist.
    if movement_bonus_count <= 1
        && attack_block_bonus_count <= 1
        && soul_harvester_count <= 1
        && burning_shield_count <= 1
        && dueling_count <= 1
        && attack_conversion_count <= 1
        && hero_damage_reduction_count <= 1
        && faction_token_mod_count <= 1
        && shapeshift_count <= 1
        && golden_grail_count <= 1
        && rush_of_adrenaline_count <= 1
        && influence_to_block_count <= 1
        && sideways_value_count <= 1
        && savage_harvesting_count <= 1
    {
        encoded.sort_unstable();
    }

    enc.write_slice(&encoded, |e, bytes| e.write_bytes(bytes));
}

// =============================================================================
// Structural equality helpers for root-relative delta elision
// =============================================================================

fn hex_tokens_match(left: &MapState, right: &MapState) -> bool {
    if left.hexes.len() != right.hexes.len() {
        return false;
    }
    left.hexes.iter().zip(right.hexes.iter()).all(|((k1, h1), (k2, h2))| {
        k1 == k2
            && h1.enemies == h2.enemies
            && match (&h1.ruins_token, &h2.ruins_token) {
                (None, None) => true,
                (Some(ra), Some(rb)) => ruins_token_eq(ra, rb),
                _ => false,
            }
    })
}

fn site_eq(a: &Site, b: &Site) -> bool {
    let Site {
        site_type,
        owner,
        is_conquered,
        is_burned,
        is_secret,
        city_color,
        mine_color,
        deep_mine_colors,
    } = a;
    *site_type == b.site_type
        && *owner == b.owner
        && *is_conquered == b.is_conquered
        && *is_burned == b.is_burned
        && *is_secret == b.is_secret
        && *city_color == b.city_color
        && *mine_color == b.mine_color
        && *deep_mine_colors == b.deep_mine_colors
}

fn ruins_token_eq(a: &RuinsToken, b: &RuinsToken) -> bool {
    let RuinsToken {
        token_id,
        is_revealed,
    } = a;
    *token_id == b.token_id && *is_revealed == b.is_revealed
}

fn hex_state_eq(a: &HexState, b: &HexState) -> bool {
    let HexState {
        coord,
        terrain,
        tile_id,
        site,
        rampaging_enemies,
        enemies,
        ruins_token,
        shield_tokens,
    } = a;
    *coord == b.coord
        && *terrain == b.terrain
        && *tile_id == b.tile_id
        && match (site, &b.site) {
            (None, None) => true,
            (Some(sa), Some(sb)) => site_eq(sa, sb),
            _ => false,
        }
        && *rampaging_enemies == b.rampaging_enemies
        && *enemies == b.enemies
        && match (ruins_token, &b.ruins_token) {
            (None, None) => true,
            (Some(ra), Some(rb)) => ruins_token_eq(ra, rb),
            _ => false,
        }
        && *shield_tokens == b.shield_tokens
}

fn hexes_full_match(left: &BTreeMap<String, HexState>, right: &BTreeMap<String, HexState>) -> bool {
    left.len() == right.len()
        && left
            .iter()
            .zip(right.iter())
            .all(|((k1, h1), (k2, h2))| k1 == k2 && hex_state_eq(h1, h2))
}

fn tile_placement_eq(a: &TilePlacement, b: &TilePlacement) -> bool {
    let TilePlacement {
        tile_id,
        center_coord,
        revealed,
        rotation,
        revealed_by,
    } = a;
    *tile_id == b.tile_id
        && *center_coord == b.center_coord
        && *revealed == b.revealed
        && *rotation == b.rotation
        && *revealed_by == b.revealed_by
}

fn tiles_match(left: &[TilePlacement], right: &[TilePlacement]) -> bool {
    left.len() == right.len()
        && left
            .iter()
            .zip(right.iter())
            .all(|(a, b)| tile_placement_eq(a, b))
}

fn tile_deck_eq(a: &TileDeck, b: &TileDeck) -> bool {
    let TileDeck {
        countryside,
        core,
        city_colors,
    } = a;
    *countryside == b.countryside && *core == b.core && *city_colors == b.city_colors
}

fn tile_slot_eq(a: &TileSlot, b: &TileSlot) -> bool {
    let TileSlot {
        coord,
        row,
        column,
        filled,
        slot_tier,
    } = a;
    *coord == b.coord
        && *row == b.row
        && *column == b.column
        && *filled == b.filled
        && *slot_tier == b.slot_tier
}

fn tile_slots_match(left: &BTreeMap<String, TileSlot>, right: &BTreeMap<String, TileSlot>) -> bool {
    left.len() == right.len()
        && left
            .iter()
            .zip(right.iter())
            .all(|((k1, s1), (k2, s2))| k1 == k2 && tile_slot_eq(s1, s2))
}

fn city_state_eq(a: &CityState, b: &CityState) -> bool {
    let CityState {
        color,
        garrison,
        level,
        secondary_color,
        partner_coord,
    } = a;
    *color == b.color
        && *garrison == b.garrison
        && *level == b.level
        && *secondary_color == b.secondary_color
        && *partner_coord == b.partner_coord
}

fn cities_match(left: &BTreeMap<String, CityState>, right: &BTreeMap<String, CityState>) -> bool {
    left.len() == right.len()
        && left
            .iter()
            .zip(right.iter())
            .all(|((k1, c1), (k2, c2))| k1 == k2 && city_state_eq(c1, c2))
}

fn ruins_token_piles_eq(a: &RuinsTokenPiles, b: &RuinsTokenPiles) -> bool {
    let RuinsTokenPiles { draw, discard } = a;
    *draw == b.draw && *discard == b.discard
}

fn precomputed_dummy_turn_eq(a: &PrecomputedDummyTurn, b: &PrecomputedDummyTurn) -> bool {
    let PrecomputedDummyTurn {
        cards_flipped,
        bonus_flipped,
        matched_color,
        deck_remaining_after,
    } = a;
    *cards_flipped == b.cards_flipped
        && *bonus_flipped == b.bonus_flipped
        && *matched_color == b.matched_color
        && *deck_remaining_after == b.deck_remaining_after
}

fn dummy_player_eq(a: &DummyPlayer, b: &DummyPlayer) -> bool {
    let DummyPlayer {
        hero,
        deck,
        discard,
        crystals,
        precomputed_turns,
        current_turn_index,
    } = a;
    *hero == b.hero
        && *deck == b.deck
        && *discard == b.discard
        && *crystals == b.crystals
        && precomputed_turns.len() == b.precomputed_turns.len()
        && precomputed_turns
            .iter()
            .zip(b.precomputed_turns.iter())
            .all(|(x, y)| precomputed_dummy_turn_eq(x, y))
        && *current_turn_index == b.current_turn_index
}

fn dummy_player_opt_eq(a: &Option<DummyPlayer>, b: &Option<DummyPlayer>) -> bool {
    match (a, b) {
        (None, None) => true,
        (Some(da), Some(db)) => dummy_player_eq(da, db),
        _ => false,
    }
}

fn ghostly_attacks_eq(a: &GhostlyAttacksState, b: &GhostlyAttacksState) -> bool {
    let GhostlyAttacksState {
        brown_token,
        red_token,
        pending_turn_triggers,
        queued_attacks,
    } = a;
    *brown_token == b.brown_token
        && *red_token == b.red_token
        && *pending_turn_triggers == b.pending_turn_triggers
        && *queued_attacks == b.queued_attacks
}

fn ghostly_attacks_opt_eq(
    a: &Option<GhostlyAttacksState>,
    b: &Option<GhostlyAttacksState>,
) -> bool {
    match (a, b) {
        (None, None) => true,
        (Some(ga), Some(gb)) => ghostly_attacks_eq(ga, gb),
        _ => false,
    }
}

// =============================================================================
// Shared exhaustive state encoders
// =============================================================================

fn encode_player_state(
    enc: &mut KeyEncoder,
    player: &PlayerState,
    root_player: Option<&PlayerState>,
    mode: KeyMode,
    play_area_order_sensitive: bool,
) {
    let PlayerState {
        id,
        hero,
        team,
        position,
        turn_move_history,
        fame,
        relic_pieces,
        level,
        blitz_bonus_level,
        reputation,
        armor,
        hand_limit,
        command_tokens,
        hand,
        deck,
        discard,
        play_area,
        removed_cards,
        drafted_aa_cards,
        pending_drafted_aa_insert,
        units,
        bonds_of_loyalty_unit_instance_id,
        attached_banners,
        skills,
        skill_cooldowns,
        skill_flip_state,
        remaining_hero_skills,
        master_of_chaos_state,
        kept_enemy_tokens,
        keepable_enemy_tokens,
        faction_tokens,
        used_faction_tokens_this_turn,
        crystals,
        spent_crystals_this_turn,
        selected_tactic,
        tactic_state,
        pure_mana,
        used_die_ids,
        mana_draw_die_ids,
        mana_used_this_turn,
        combat_accumulator,
        move_points,
        influence_points,
        healing_points,
        enemies_defeated_this_turn,
        cards_played_this_turn,
        wounds_healed_from_hand_this_turn,
        units_healed_this_turn,
        units_attacked_or_blocked_this_turn,
        units_recruited_this_interaction,
        units_recruited_this_turn,
        spell_colors_cast_this_turn,
        spells_cast_by_color_this_turn,
        meditation_hand_limit_bonus,
        wounds_received_this_turn,
        time_bending_set_aside_cards,
        mysterious_box_state,
        maze_entry,
        last_move_from,
        end_turn_step,
        scheduled_card_effects,
        pending_incantation_crystal_rolls,
        flags,
        pending,
    } = player;

    let PendingQueue {
        active: pending_active_opt,
        deferred: pending_deferred_arr,
        continuation: pending_continuation,
        stashed_turn_start_pending,
        mana_overload: pending_mana_overload,
    } = pending;

    // Hand/play_area/pure_mana order is only permutation-invariant when no active
    // pending choice exists; pending choices can store hand indices (`DiscardThenContinue`,
    // `BoostTarget`), read `play_area.last()`, or store `token_index` (`PolarizationConvert`).
    // Restricted (`cannot_power_spells`) or immediate-spend tokens also make `pure_mana`
    // order significant because token consumers select matching tokens by priority/order.
    // In Turn mode, Polarization and Regenerate (or Circlet of Proficiency borrowing them)
    // build pending choice indices in `pure_mana` Vec order, so preserve order when usable.
    let has_active_pending = pending_active_opt.is_some();
    let has_restricted_mana = pure_mana
        .iter()
        .any(|token| token.cannot_power_spells || token.is_immediate_spend());
    let has_mana_order_sensitive_skill = mode == KeyMode::Turn
        && pure_mana.len() > 1
        && (hand
            .iter()
            .any(|card| card.as_str() == CARD_CIRCLET_OF_PROFICIENCY)
            || skills.iter().any(|skill_id| {
                matches!(
                    skill_id.as_str(),
                    SKILL_ARYTHEA_POLARIZATION
                        | SKILL_KRANG_REGENERATE
                        | SKILL_BRAEVALAR_REGENERATE
                ) && !skill_cooldowns.used_this_turn.contains(skill_id)
                    && !skill_cooldowns.used_this_round.contains(skill_id)
                    && !skill_cooldowns.used_this_combat.contains(skill_id)
                    && !skill_flip_state.flipped_skills.contains(skill_id)
            }));
    let preserve_hand_order = match mode {
        // Turn transposition keys MUST always preserve exact `hand` index order so merged
        // MCTS DAG nodes retain 100% `LegalActionSet` action-index alignment.
        KeyMode::Turn => true,
        // Standalone keys (`root.is_none()`) and hands containing `stout_resolve` also keep
        // `hand` order distinct because powered Stout Resolve discards non-Wound cards by position.
        KeyMode::Combat => {
            root_player.is_none()
                || has_active_pending
                || hand.iter().any(|card| card.as_str() == CARD_STOUT_RESOLVE)
        }
    };

    enc.write_if_changed(root_player.is_some_and(|rp| *id == rp.id), |e| {
        e.write_str(id.as_str());
    });
    if mode == KeyMode::Turn {
        enc.write_if_changed(root_player.is_some_and(|rp| *hero == rp.hero), |e| {
            e.write_hero(*hero);
        });
        enc.write_if_changed(root_player.is_some_and(|rp| *team == rp.team), |e| {
            e.write_option(team, |e, t| e.write_team(*t));
        });
        enc.write_option(position, |e, h| e.write_hex_coord(*h));
        enc.write_slice(turn_move_history, |e, h| e.write_hex_coord(*h));
        enc.write_option(last_move_from, |e, h| e.write_hex_coord(*h));
        enc.write_if_changed(
            root_player.is_some_and(|rp| *drafted_aa_cards == rp.drafted_aa_cards),
            |e| e.write_slice(drafted_aa_cards, |e, c| e.write_str(c.as_str())),
        );
        enc.write_bool(*pending_drafted_aa_insert);
        enc.write_u32(*pending_incantation_crystal_rolls);
    }

    enc.write_u32(((*fame << 1) ^ (*fame >> 31)) as u32);
    enc.write_u32(*relic_pieces);
    enc.write_u32(*level);
    let pending_blitz_bonus_level = if *blitz_bonus_level > *level {
        *blitz_bonus_level
    } else {
        0
    };
    enc.write_u32(pending_blitz_bonus_level);
    enc.write_i8(*reputation);
    enc.write_u32(*armor);
    enc.write_u32(*hand_limit);
    enc.write_u32(*command_tokens);

    if preserve_hand_order {
        enc.write_slice(hand, |e, c| e.write_str(c.as_str()));
    } else {
        let sorted_hand = sorted_clone(hand);
        enc.write_slice(&sorted_hand, |e, c| e.write_str(c.as_str()));
    }
    if has_active_pending || play_area_order_sensitive {
        enc.write_slice(play_area, |e, c| e.write_str(c.as_str()));
    } else {
        let sorted_play = sorted_clone(play_area);
        enc.write_slice(&sorted_play, |e, c| e.write_str(c.as_str()));
    }

    if has_active_pending || has_restricted_mana || has_mana_order_sensitive_skill {
        enc.write_slice(pure_mana, |e, t| e.write_mana_token(t));
    } else {
        let sorted_mana = sorted_clone(pure_mana);
        enc.write_slice(&sorted_mana, |e, t| e.write_mana_token(t));
    }

    // Rarely-mutated player fields are elided to a 1-byte tag when equal to `root`.
    enc.write_if_changed(root_player.is_some_and(|rp| *deck == rp.deck), |e| {
        e.write_slice(deck, |e, c| e.write_str(c.as_str()));
    });
    enc.write_if_changed(root_player.is_some_and(|rp| *discard == rp.discard), |e| {
        e.write_slice(discard, |e, c| e.write_str(c.as_str()));
    });
    let sorted_removed = sorted_clone(removed_cards);
    enc.write_slice(&sorted_removed, |e, c| e.write_str(c.as_str()));

    enc.write_slice(units, |e, u| e.write_unit(u));
    enc.write_if_changed(
        root_player.is_some_and(|rp| {
            *bonds_of_loyalty_unit_instance_id == rp.bonds_of_loyalty_unit_instance_id
        }),
        |e| {
            e.write_option(bonds_of_loyalty_unit_instance_id, |e, id| {
                e.write_str(id.as_str())
            })
        },
    );
    enc.write_if_changed(
        root_player.is_some_and(|rp| *attached_banners == rp.attached_banners),
        |e| {
            e.write_slice(attached_banners, |e, b| {
                let BannerAttachment {
                    banner_id,
                    unit_instance_id,
                    is_used_this_round,
                } = b;
                e.write_str(banner_id.as_str());
                e.write_str(unit_instance_id.as_str());
                e.write_bool(*is_used_this_round);
            });
        },
    );
    enc.write_if_changed(root_player.is_some_and(|rp| *skills == rp.skills), |e| {
        e.write_slice(skills, |e, s| e.write_str(s.as_str()));
    });

    let SkillCooldowns {
        used_this_round,
        used_this_turn,
        used_this_combat,
        active_until_next_turn,
    } = skill_cooldowns;
    for list in [
        used_this_round,
        used_this_turn,
        used_this_combat,
        active_until_next_turn,
    ] {
        let sorted = sorted_clone(list);
        enc.write_slice(&sorted, |e, s| e.write_str(s.as_str()));
    }

    // `enumerate_skill_flip_backs` iterates `flipped_skills` in Vec order, so Turn mode
    // preserves order to keep `LegalAction::FlipSkillBack` indices aligned on merged nodes.
    let SkillFlipState { flipped_skills } = skill_flip_state;
    if mode == KeyMode::Turn {
        enc.write_slice(flipped_skills, |e, s| e.write_str(s.as_str()));
    } else {
        let sorted_flipped = sorted_clone(flipped_skills);
        enc.write_slice(&sorted_flipped, |e, s| e.write_str(s.as_str()));
    }

    enc.write_if_changed(
        root_player.is_some_and(|rp| *remaining_hero_skills == rp.remaining_hero_skills),
        |e| e.write_slice(remaining_hero_skills, |e, s| e.write_str(s.as_str())),
    );
    enc.write_if_changed(
        root_player.is_some_and(|rp| *master_of_chaos_state == rp.master_of_chaos_state),
        |e| {
            e.write_option(master_of_chaos_state, |e, m| {
                let MasterOfChaosState {
                    position,
                    free_rotate_available,
                } = m;
                e.write_mana_color(*position);
                e.write_bool(*free_rotate_available);
            });
        },
    );
    let write_kept_token = |e: &mut KeyEncoder, k: &KeptEnemyToken| {
        let KeptEnemyToken {
            enemy_id,
            token_id,
            name,
            attack,
            attack_element,
            armor,
        } = k;
        e.write_str(enemy_id.as_str());
        e.write_option(token_id, |e, tid| e.write_str(tid.as_str()));
        e.write_str(name);
        e.write_u32(*attack);
        e.write_element(*attack_element);
        e.write_u32(*armor);
    };
    enc.write_if_changed(
        root_player.is_some_and(|rp| *kept_enemy_tokens == rp.kept_enemy_tokens),
        |e| e.write_slice(kept_enemy_tokens, write_kept_token),
    );
    enc.write_if_changed(
        root_player.is_some_and(|rp| *keepable_enemy_tokens == rp.keepable_enemy_tokens),
        |e| e.write_slice(keepable_enemy_tokens, write_kept_token),
    );

    enc.write_crystals(*crystals);
    enc.write_if_changed(
        root_player.is_some_and(|rp| faction_tokens_canonical_eq(faction_tokens, &rp.faction_tokens)),
        |e| {
            let sorted_tokens = sorted_faction_tokens(faction_tokens);
            e.write_slice(&sorted_tokens, |e, t| {
                let OwnedFactionToken {
                    token_id,
                    acquired_this_turn,
                } = t;
                e.write_str(token_id.as_str());
                e.write_bool(*acquired_this_turn);
            });
        },
    );
    let sorted_used_faction_tokens = sorted_clone(used_faction_tokens_this_turn);
    enc.write_slice(&sorted_used_faction_tokens, |e, id| {
        e.write_str(id.as_str())
    });
    enc.write_crystals(*spent_crystals_this_turn);
    enc.write_if_changed(
        root_player.is_some_and(|rp| *selected_tactic == rp.selected_tactic),
        |e| e.write_option(selected_tactic, |e, t| e.write_str(t.as_str())),
    );
    enc.write_if_changed(
        root_player.is_some_and(|rp| *tactic_state == rp.tactic_state),
        |e| {
            let TacticState {
                stored_mana_die,
                mana_steal_used_this_turn,
                sparing_power_stored,
                extra_turn_pending,
                mana_search_used_this_turn,
            } = tactic_state;
            e.write_option(stored_mana_die, |e, d| {
                let StoredManaDie { die_id, color } = d;
                e.write_str(die_id.as_str());
                e.write_mana_color(*color);
            });
            e.write_bool(*mana_steal_used_this_turn);
            e.write_slice(sparing_power_stored, |e, c| e.write_str(c.as_str()));
            e.write_bool(*extra_turn_pending);
            e.write_bool(*mana_search_used_this_turn);
        },
    );

    // `return_player_dice` consumes RNG rolls in `used_die_ids` order on `EndTurn`, and
    // `eligible_source_opening_dice` builds Source Opening choice options in spend order.
    // Preserve Vec order in Turn mode while keeping Combat mode unchanged.
    if mode == KeyMode::Turn {
        enc.write_slice(used_die_ids, |e, id| e.write_str(id.as_str()));
    } else {
        let sorted_used_dice = sorted_clone(used_die_ids);
        enc.write_slice(&sorted_used_dice, |e, id| e.write_str(id.as_str()));
    }
    let sorted_draw_dice = sorted_clone(mana_draw_die_ids);
    enc.write_slice(&sorted_draw_dice, |e, id| e.write_str(id.as_str()));
    let sorted_mana_used = sorted_unstable_copy(mana_used_this_turn);
    enc.write_slice(&sorted_mana_used, |e, c| e.write_mana_color(*c));

    let CombatAccumulator {
        attack,
        assigned_attack,
        block,
        block_elements,
        swift_block_elements,
        assigned_block,
        assigned_block_elements,
    } = combat_accumulator;
    enc.write_accumulated_attack(attack);
    enc.write_accumulated_attack(assigned_attack);
    enc.write_u32(*block);
    enc.write_elemental_values(block_elements);
    enc.write_elemental_values(swift_block_elements);
    enc.write_u32(*assigned_block);
    enc.write_elemental_values(assigned_block_elements);

    enc.write_u32(*move_points);
    enc.write_u32(*influence_points);
    enc.write_u32(*healing_points);
    enc.write_u32(*enemies_defeated_this_turn);
    enc.write_u8(*cards_played_this_turn);
    enc.write_u32(*wounds_healed_from_hand_this_turn);

    let sorted_units_healed = sorted_clone(units_healed_this_turn);
    enc.write_slice(&sorted_units_healed, |e, id| e.write_str(id.as_str()));
    let sorted_units_attacked_or_blocked = sorted_clone(units_attacked_or_blocked_this_turn);
    enc.write_slice(&sorted_units_attacked_or_blocked, |e, id| {
        e.write_str(id.as_str())
    });
    let sorted_units_recruited = sorted_clone(units_recruited_this_interaction);
    enc.write_slice(&sorted_units_recruited, |e, id| e.write_str(id.as_str()));
    let sorted_units_recruited_turn = sorted_clone(units_recruited_this_turn);
    enc.write_slice(&sorted_units_recruited_turn, |e, id| e.write_str(id.as_str()));
    let sorted_spell_colors = sorted_unstable_copy(spell_colors_cast_this_turn);
    enc.write_slice(&sorted_spell_colors, |e, c| e.write_mana_color(*c));
    enc.write_usize(spells_cast_by_color_this_turn.len());
    for (color, count) in spells_cast_by_color_this_turn {
        enc.write_mana_color(*color);
        enc.write_u32(*count);
    }
    enc.write_u32(*meditation_hand_limit_bonus);

    let WoundsReceived {
        hand: wh,
        discard: wd,
    } = *wounds_received_this_turn;
    enc.write_u32(wh);
    enc.write_u32(wd);

    enc.write_if_changed(
        root_player.is_some_and(|rp| {
            *time_bending_set_aside_cards == rp.time_bending_set_aside_cards
        }),
        |e| e.write_slice(time_bending_set_aside_cards, |e, c| e.write_str(c.as_str())),
    );
    enc.write_if_changed(
        root_player.is_some_and(|rp| *mysterious_box_state == rp.mysterious_box_state),
        |e| {
            e.write_option(mysterious_box_state, |e, mb| {
                let MysteriousBoxState {
                    revealed_artifact_id,
                    used_as,
                    played_card_from_hand_before_play,
                } = mb;
                e.write_str(revealed_artifact_id.as_str());
                e.write_u8(match used_as {
                    MysteriousBoxUsage::Unused => 0,
                    MysteriousBoxUsage::Basic => 1,
                    MysteriousBoxUsage::Powered => 2,
                    MysteriousBoxUsage::Banner => 3,
                });
                e.write_bool(*played_card_from_hand_before_play);
            });
        },
    );

    enc.write_u8(match end_turn_step {
        EndTurnStage::Start => 0,
        EndTurnStage::ScheduledEffects => 1,
        EndTurnStage::BannerProtection => 2,
        EndTurnStage::SourceOpening => 3,
        EndTurnStage::PrepareLevelUps => 4,
        EndTurnStage::LevelUpRewards => 5,
        EndTurnStage::AfterLongNight => 6,
        EndTurnStage::IncantationCrystalRolls => 7,
        EndTurnStage::CombatRewards => 8,
    });

    if scheduled_card_effects.is_empty() {
        enc.write_u8(0);
    } else {
        enc.write_u8(1);
        let bytes = serde_json::to_vec(scheduled_card_effects)
            .expect("ScheduledCardEffect serialization must be infallible");
        enc.write_bytes(&bytes);
    }

    enc.write_u32(flags.bits());

    enc.write_option_json(pending_active_opt, "ActivePending");
    if pending_deferred_arr.is_empty() {
        enc.write_u8(0);
    } else {
        enc.write_u8(1);
        let bytes = serde_json::to_vec(pending_deferred_arr)
            .expect("DeferredPending serialization must be infallible");
        enc.write_bytes(&bytes);
    }
    if pending_continuation.is_empty() {
        enc.write_u8(0);
    } else {
        enc.write_u8(1);
        let bytes = serde_json::to_vec(pending_continuation)
            .expect("pending continuation serialization must be infallible");
        enc.write_bytes(&bytes);
    }
    enc.write_option_json(stashed_turn_start_pending, "stashed_turn_start_pending");
    enc.write_option_json(pending_mana_overload, "pending mana overload");

    enc.write_option(maze_entry, |e, entry| {
        let MazeEntryState {
            hex_coord,
            site_type,
            chosen_unit_instance_id,
            baseline_move_points,
        } = entry;
        e.write_hex_coord(*hex_coord);
        e.write_str(site_type.as_str());
        e.write_option(chosen_unit_instance_id, |e, id| {
            e.write_str(id.as_str());
        });
        e.write_u32(*baseline_move_points);
    });
}

fn encode_combat_state(enc: &mut KeyEncoder, combat_state: &CombatState, mode: KeyMode) {
    let CombatState {
        phase,
        enemies,
        wounds_this_combat,
        wounds_added_to_hand_this_combat,
        fame_gained,
        is_at_fortified_site,
        is_wall_fortified,
        wall_fortified_enemy_ids,
        units_allowed,
        allowed_unit_instance_id,
        maze_path,
        night_mana_rules,
        assault_origin,
        combat_hex_coord,
        all_damage_blocked_this_phase,
        discard_enemies_on_failure,
        combat_context,
        fame_multiplier,
        per_enemy_attack,
        cumbersome_reductions,
        cumbersome_attack_reductions,
        attack_damage_absorbed,
        used_defend,
        defend_bonuses,
        vampiric_armor_bonus,
        paid_thugs_damage_influence,
        paid_thugs_damage_influence_by_player,
        damage_redirects,
        enemy_assignments,
        cooperative_participants,
        active_cooperative_participant_idx,
        paid_heroes_assault_influence,
        declared_attack_targets,
        declared_attack_type,
        has_paralyze_damage_to_hero,
        wounds_to_hand_by_player,
        non_enemy_wounds_to_hand_pre_attack,
        phase_defeats,
        city_color,
        secondary_city_color,
        defeat_order: _,
        faction_leader_attacked_in_phase,
        exhausted_leader_ids,
        interactive_combat,
    } = combat_state;

    enc.write_u8(match phase {
        CombatPhase::RangedSiege => 0,
        CombatPhase::Block => 1,
        CombatPhase::AssignDamage => 2,
        CombatPhase::Attack => 3,
    });
    enc.write_slice(enemies, |e, enemy| e.write_enemy(enemy));
    enc.write_u32(*wounds_this_combat);
    enc.write_bool(*wounds_added_to_hand_this_combat);
    enc.write_u32(*fame_gained);
    enc.write_bool(*is_at_fortified_site);
    enc.write_bool(*is_wall_fortified);
    enc.write_usize(wall_fortified_enemy_ids.len());
    for id in wall_fortified_enemy_ids {
        enc.write_str(id.as_str());
    }
    enc.write_bool(*units_allowed);
    enc.write_option(allowed_unit_instance_id, |e, id| e.write_str(id.as_str()));
    enc.write_option(maze_path, |e, p| e.write_maze_path(*p));
    enc.write_bool(*night_mana_rules);
    enc.write_option(assault_origin, |e, h| e.write_hex_coord(*h));
    enc.write_option(combat_hex_coord, |e, h| e.write_hex_coord(*h));
    enc.write_bool(*all_damage_blocked_this_phase);
    enc.write_bool(*discard_enemies_on_failure);
    enc.write_u8(match combat_context {
        CombatContext::Standard => 0,
        CombatContext::BurnMonastery => 1,
        CombatContext::CooperativeAssault => 2,
        CombatContext::AncientRuins => 3,
        CombatContext::OtherPlayerFortifiedSite => 4,
        CombatContext::Volkare => 5,
        CombatContext::MazeOrLabyrinth => 6,
        CombatContext::Pursuit => 7,
        CombatContext::LiberateLocation => 8,
        CombatContext::Incantation => 9,
        CombatContext::DestroyedCity => 10,
        CombatContext::VolkarePursuit => 11,
        CombatContext::GhostlyAttack => 12,
    });
    enc.write_u32(*fame_multiplier);

    enc.write_usize(per_enemy_attack.len());
    for (k, v) in per_enemy_attack {
        enc.write_str(k);
        enc.write_accumulated_attack(v);
    }
    for map_u32 in [cumbersome_reductions, defend_bonuses, vampiric_armor_bonus] {
        enc.write_usize(map_u32.len());
        for (k, v) in map_u32 {
            enc.write_str(k);
            enc.write_u32(*v);
        }
    }
    for map_per_attack in [cumbersome_attack_reductions, attack_damage_absorbed] {
        enc.write_usize(map_per_attack.len());
        for (enemy_id, per_attack) in map_per_attack {
            enc.write_str(enemy_id);
            enc.write_usize(per_attack.len());
            for (&attack_idx, &amount) in per_attack {
                enc.write_usize(attack_idx);
                enc.write_u32(amount);
            }
        }
    }
    for map_str in [used_defend, damage_redirects] {
        enc.write_usize(map_str.len());
        for (k, v) in map_str {
            enc.write_str(k);
            enc.write_str(v);
        }
    }
    enc.write_usize(paid_thugs_damage_influence.len());
    for (k, v) in paid_thugs_damage_influence {
        enc.write_str(k);
        enc.write_bool(*v);
    }
    enc.write_usize(paid_thugs_damage_influence_by_player.len());
    for (player_id, unit_ids) in paid_thugs_damage_influence_by_player {
        enc.write_str(player_id.as_str());
        enc.write_usize(unit_ids.len());
        for unit_id in unit_ids {
            enc.write_str(unit_id.as_str());
        }
    }
    enc.write_option(enemy_assignments, |e, assignments| {
        e.write_usize(assignments.len());
        for (k, list) in assignments {
            e.write_str(k);
            e.write_slice(list, |e, s| e.write_str(s));
        }
    });
    if mode == KeyMode::Turn {
        enc.write_slice(cooperative_participants, |e, pid| e.write_str(pid.as_str()));
        enc.write_option(active_cooperative_participant_idx, |e, idx| {
            e.write_usize(*idx)
        });
    }
    enc.write_bool(*paid_heroes_assault_influence);
    // Preserve declared target order: `auto_assign_defend` assigns Defend bonuses
    // greedily in the declared target slice's order.
    enc.write_option(declared_attack_targets, |e, targets| {
        e.write_slice(targets, |e, id| e.write_str(id.as_str()));
    });
    enc.write_option(declared_attack_type, |e, at| {
        e.write_u8(match at {
            CombatType::Melee => 0,
            CombatType::Ranged => 1,
            CombatType::Siege => 2,
        });
    });
    enc.write_bool(*has_paralyze_damage_to_hero);
    enc.write_usize(wounds_to_hand_by_player.len());
    for (player_id, count) in wounds_to_hand_by_player {
        enc.write_str(player_id.as_str());
        enc.write_u32(*count);
    }
    enc.write_usize(non_enemy_wounds_to_hand_pre_attack.len());
    for player_id in non_enemy_wounds_to_hand_pre_attack {
        enc.write_str(player_id.as_str());
    }
    enc.write_u32(*phase_defeats);
    enc.write_usize(faction_leader_attacked_in_phase.len());
    for (instance_id, player_id) in faction_leader_attacked_in_phase {
        enc.write_str(instance_id.as_str());
        enc.write_str(player_id.as_str());
    }
    enc.write_usize(exhausted_leader_ids.len());
    for instance_id in exhausted_leader_ids {
        enc.write_str(instance_id.as_str());
    }
    let encode_opt_color = |color: Option<BasicManaColor>| match color {
        None => 0u8,
        Some(BasicManaColor::Red) => 1,
        Some(BasicManaColor::Blue) => 2,
        Some(BasicManaColor::Green) => 3,
        Some(BasicManaColor::White) => 4,
    };
    enc.write_u8(encode_opt_color(*city_color) + 5 * encode_opt_color(*secondary_city_color));
    // Encode only the chronological player sequence for city-shield-eligible defeats via the
    // canonical `combat::collect_city_shield_owners` helper so transposition keys and city
    // shield attribution share one single source of truth.
    let eligible_defeat_players = crate::combat::collect_city_shield_owners(combat_state);
    enc.write_slice(&eligible_defeat_players, |e, pid| e.write_str(pid.as_str()));
    enc.write_option(interactive_combat, |e, ic| {
        let InteractiveCombatState {
            overseer_id,
            target_enemy_instance_id,
            selected_color,
            reveal_status,
            bonus_fame_settled,
        } = ic;
        e.write_str(overseer_id.as_str());
        e.write_str(target_enemy_instance_id.as_str());
        e.write_option(selected_color, |e, color| e.write_mana_color(*color));
        e.write_u8(match reveal_status {
            InteractiveCombatRevealStatus::AwaitingSelection => 0,
            InteractiveCombatRevealStatus::RuledOutWhite => 1,
            InteractiveCombatRevealStatus::RuledOutRed => 2,
            InteractiveCombatRevealStatus::Revealed => 3,
        });
        e.write_bool(*bonus_fame_settled);
    });
}

fn encode_map_full(enc: &mut KeyEncoder, map: &MapState, root_map: Option<&MapState>) {
    let MapState {
        hexes,
        tiles,
        tile_deck,
        tile_slots,
        walls,
        overlay_tiles,
        liberation_sites,
        maze_path_shields,
        defeated_rampaging_hexes,
        setup_tile_ids,
    } = map;

    enc.write_if_changed(
        root_map.is_some_and(|rm| hexes_full_match(hexes, &rm.hexes)),
        |e| {
            e.write_usize(hexes.len());
            for (coord_key, hex) in hexes {
                e.write_str(coord_key);
                e.write_hex_state_full(hex);
            }
        },
    );
    enc.write_if_changed(
        root_map.is_some_and(|rm| tiles_match(tiles, &rm.tiles)),
        |e| e.write_slice(tiles, |e, tp| e.write_tile_placement(tp)),
    );
    enc.write_if_changed(
        root_map.is_some_and(|rm| tile_deck_eq(tile_deck, &rm.tile_deck)),
        |e| e.write_tile_deck(tile_deck),
    );
    enc.write_if_changed(
        root_map.is_some_and(|rm| tile_slots_match(tile_slots, &rm.tile_slots)),
        |e| {
            e.write_usize(tile_slots.len());
            for (coord_key, slot) in tile_slots {
                e.write_str(coord_key);
                e.write_tile_slot(slot);
            }
        },
    );
    enc.write_if_changed(
        root_map.is_some_and(|rm| {
            *walls == rm.walls
                && *overlay_tiles == rm.overlay_tiles
                && *liberation_sites == rm.liberation_sites
                && *maze_path_shields == rm.maze_path_shields
                && *defeated_rampaging_hexes == rm.defeated_rampaging_hexes
                && *setup_tile_ids == rm.setup_tile_ids
        }),
        |e| {
            e.write_usize(walls.len());
            for edge in walls {
                e.write_hex_edge(*edge);
            }
            e.write_usize(overlay_tiles.len());
            for (coord_key, ot) in overlay_tiles {
                let OverlayTile {
                    overlay_type,
                    coord,
                } = ot;
                e.write_str(coord_key);
                e.write_overlay_tile_type(*overlay_type);
                e.write_hex_coord(*coord);
            }
            e.write_usize(liberation_sites.len());
            for (coord_key, ls) in liberation_sites {
                e.write_str(coord_key);
                e.write_liberation_site(ls);
            }
            e.write_usize(maze_path_shields.len());
            for (coord_key, paths) in maze_path_shields {
                e.write_str(coord_key);
                e.write_usize(paths.len());
                for (&path, pid) in paths {
                    e.write_maze_path(path);
                    e.write_str(pid.as_str());
                }
            }
            e.write_usize(defeated_rampaging_hexes.len());
            for (coord_key, types) in defeated_rampaging_hexes {
                e.write_str(coord_key);
                e.write_slice(types, |e, rt| e.write_rampaging_type(*rt));
            }
            e.write_usize(setup_tile_ids.len());
            for &tile_id in setup_tile_ids {
                e.write_tile_id(tile_id);
            }
        },
    );
}

fn encode_game_state(
    state: &GameState,
    root: Option<&GameState>,
    mode: KeyMode,
) -> Box<[u8]> {
    let mut enc = KeyEncoder::new();

    let GameState {
        // Monotonic counters and transient buffers (explicitly omitted in both modes).
        action_epoch: _,
        next_instance_counter: _,
        event_buffer: _,
        // Post-combat summary: omitted in Combat mode (always None while combat is active),
        // encoded in Turn mode because Vampiric Chalice reads `completed_combat.enemies_defeated`.
        completed_combat,
        // Immutable setup configuration: encoded in standalone Turn keys so states from
        // different scenario configurations cannot alias; omitted in root-relative keys
        // (constant for the lifetime of a game) and Combat keys.
        scenario_config,
        // Overworld / round / scenario metadata (omitted in Combat mode, encoded in Turn mode).
        phase,
        darkness_fallen,
        portal_closed,
        round,
        turn_order,
        current_player_index,
        round_phase,
        available_tactics,
        removed_tactics,
        dummy_player_tactic,
        tactics_selection_order,
        current_tactic_selector,
        city_level,
        cities,
        scenario_id,
        scenario_end_triggered,
        final_turns_remaining,
        winning_player_id,
        pending_cooperative_assault,
        cooperative_assault,
        pending_cooperative_assault_end_turn,
        pursuing_enemies,
        pending_volkare_attack,
        last_volkare_attack_outcome,
        pending_volkare_coop,
        last_volkare_coop_outcome,
        final_score_result,
        volkare,
        volkare_camp,
        pvp_combat,
        ruins_tokens,
        night_incantation_players,
        ghostly_attacks,
        pending_action_upgrades,
        hero_auction,
        volkare_quest,
        initial_aa_draft,
        // Shared state encoded in both modes (with fuller detail in Turn mode where applicable).
        end_of_round_announced_by,
        players_with_final_turn,
        faction_leaders,
        dummy_player,
        turn_number,
        time_of_day,
        players,
        map,
        combat,
        source,
        offers,
        enemy_tokens,
        faction_tokens: faction_token_piles,
        decks,
        active_modifiers,
        rng,
        wound_pile_count,
        game_ended,
        interactive_skill_center,
        pending_source_opening_returns,
        magical_seals,
        pending_ghostly_attack,
        combat_garrison_fame_gained,
    } = state;

    enc.write_if_changed(
        root.is_some_and(|r| {
            *end_of_round_announced_by == r.end_of_round_announced_by
                && *players_with_final_turn == r.players_with_final_turn
                && (mode == KeyMode::Turn || dummy_player.is_some() == r.dummy_player.is_some())
        }),
        |e| {
            e.write_option(end_of_round_announced_by, |e, pid| e.write_str(pid.as_str()));
            e.write_slice(players_with_final_turn, |e, pid| e.write_str(pid.as_str()));
            if mode == KeyMode::Combat {
                e.write_bool(dummy_player.is_some());
            }
        },
    );
    enc.write_if_changed(root.is_some_and(|r| *turn_number == r.turn_number), |e| {
        e.write_u32(*turn_number);
    });
    enc.write_if_changed(root.is_some_and(|r| *time_of_day == r.time_of_day), |e| {
        e.write_u8(match time_of_day {
            TimeOfDay::Day => 0,
            TimeOfDay::Night => 1,
        });
    });
    enc.write_if_changed(
        root.is_some_and(|r| {
            magical_seals == &r.magical_seals
                && *combat_garrison_fame_gained == r.combat_garrison_fame_gained
                && (mode == KeyMode::Turn
                    || pending_ghostly_attack
                        .as_ref()
                        .map(|p| (p.target_player_idx, p.phase))
                        == r.pending_ghostly_attack
                            .as_ref()
                            .map(|p| (p.target_player_idx, p.phase)))
        }),
        |e| {
            e.write_slice(magical_seals, |e, seal| {
                let MagicalSeal {
                    row,
                    threshold,
                    color,
                } = *seal;
                e.write_u32(row);
                e.write_u32(threshold);
                e.write_mana_color(color);
            });
            e.write_u32(*combat_garrison_fame_gained);
            if mode == KeyMode::Combat {
                e.write_bool(pending_ghostly_attack.is_some());
                if let Some(pending) = pending_ghostly_attack {
                    e.write_usize(pending.target_player_idx);
                    e.write_u8(match pending.phase {
                        GhostlyAttackPhase::AwaitingResponse => 0,
                        GhostlyAttackPhase::InLimitedCombat => 1,
                        GhostlyAttackPhase::InFullTurn => 2,
                    });
                }
            }
        },
    );

    match mode {
        KeyMode::Combat => {
            let root_player = root.map(|r| &r.players[0]);
            encode_player_state(&mut enc, &players[0], root_player, KeyMode::Combat, false);
        }
        KeyMode::Turn => {
            // `play_area` order is observable on `EndTurn` when Time Bending returns
            // played cards to hand in `play_area` order, Long Night shuffles `discard`
            // (after appending `play_area`) with `state.rng`, or round reset shuffles
            // `all_cards` with `state.rng`.
            let global_play_area_order_sensitive = end_of_round_announced_by.is_some()
                || active_modifiers.iter().any(|m| {
                    matches!(
                        m.effect,
                        ModifierEffect::RuleOverride {
                            rule: RuleOverride::TimeBendingActive
                        }
                    )
                })
                || offers
                    .spells
                    .iter()
                    .any(|c| c.as_str() == CARD_SPACE_BENDING);
            enc.write_usize(players.len());
            for (idx, player) in players.iter().enumerate() {
                let root_player = root.and_then(|r| r.players.get(idx));
                let play_area_order_sensitive = global_play_area_order_sensitive
                    || player.deck.is_empty()
                    || (player.selected_tactic.as_ref().map(|t| t.as_str())
                        == Some(TACTIC_LONG_NIGHT)
                        && !player.flags.contains(PlayerFlags::TACTIC_FLIPPED))
                    || player
                        .hand
                        .iter()
                        .chain(player.play_area.iter())
                        .any(|c| c.as_str() == CARD_SPACE_BENDING);
                encode_player_state(
                    &mut enc,
                    player,
                    root_player,
                    KeyMode::Turn,
                    play_area_order_sensitive,
                );
            }
        }
    }

    // Shield marks change mid-combat (the level marker itself only moves afterwards);
    // Turn mode also encodes initial_level and overworld position.
    enc.write_usize(faction_leaders.len());
    for (faction, leader) in faction_leaders {
        let FactionLeaderState {
            faction: _,
            initial_level,
            current_level,
            marked_levels,
            position,
            defeated,
        } = leader;
        enc.write_str(mk_data::faction_leaders::leader_id_for_faction(*faction));
        enc.write_u8(*current_level);
        enc.write_bool(*defeated);
        enc.write_usize(marked_levels.len());
        for (level, owner) in marked_levels {
            enc.write_u8(*level);
            enc.write_str(owner.as_str());
        }
        if mode == KeyMode::Turn {
            enc.write_u8(*initial_level);
            enc.write_option(position, |e, h| e.write_hex_coord(*h));
        }
    }

    enc.write_option(combat, |e, combat_state| {
        encode_combat_state(e, combat_state, mode);
    });

    let ManaSource { dice } = source;
    enc.write_slice(dice, |e, die| e.write_source_die(die));
    encode_modifiers(&mut enc, active_modifiers);
    let RngState { seed, counter } = *rng;
    enc.write_u32(seed);
    enc.write_u32(counter);
    enc.write_option(wound_pile_count, |e, c| e.write_u32(*c));
    enc.write_bool(*game_ended);

    let write_center_placement = |e: &mut KeyEncoder, placement: &InteractiveSkillPlacement| {
        let InteractiveSkillPlacement {
            skill_id,
            owner_id,
            placement_turn,
            payload,
        } = placement;
        e.write_str(skill_id.as_str());
        e.write_str(owner_id.as_str());
        e.write_u32(*placement_turn);
        match payload {
            InteractiveSkillPayload::PrayerOfWeather => e.write_u8(0),
            InteractiveSkillPayload::RitualOfPain => e.write_u8(1),
            InteractiveSkillPayload::NaturesVengeance => e.write_u8(2),
            InteractiveSkillPayload::ManaOverload { marked_color } => {
                e.write_u8(3);
                e.write_mana_color(*marked_color);
            }
            InteractiveSkillPayload::ManaEnhancement { marked_color } => {
                e.write_u8(4);
                e.write_basic_mana_color(*marked_color);
            }
            InteractiveSkillPayload::SourceOpening => e.write_u8(5),
            InteractiveSkillPayload::WolfsHowl => e.write_u8(6),
        }
    };
    let write_source_opening_return = |e: &mut KeyEncoder, returned: &ReturnedSourceOpening| {
        let ReturnedSourceOpening {
            owner_id,
            returning_player_id,
            used_die_count_at_return,
        } = returned;
        e.write_str(owner_id.as_str());
        e.write_str(returning_player_id.as_str());
        e.write_u32(*used_die_count_at_return);
    };
    // `enumerate_returnable_skills` iterates `interactive_skill_center` in Vec order, and
    // `check_source_opening_crystal` pops from `pending_source_opening_returns` via `rposition`.
    // Preserve Vec order in Turn mode to keep action indices and settlement order exact.
    if mode == KeyMode::Turn {
        enc.write_slice(interactive_skill_center, write_center_placement);
        enc.write_slice(pending_source_opening_returns, write_source_opening_return);
    } else {
        let sorted_center = sorted_clone(interactive_skill_center);
        enc.write_slice(&sorted_center, write_center_placement);
        let sorted_source_opening_returns = sorted_clone(pending_source_opening_returns);
        enc.write_slice(&sorted_source_opening_returns, write_source_opening_return);
    }

    enc.write_if_changed(root.is_some_and(|r| *enemy_tokens == r.enemy_tokens), |e| {
        e.write_enemy_token_piles(enemy_tokens);
    });
    enc.write_if_changed(
        root.is_some_and(|r| *faction_token_piles == r.faction_tokens),
        |e| {
            e.write_faction_token_piles(faction_token_piles);
        },
    );
    enc.write_if_changed(root.is_some_and(|r| *decks == r.decks), |e| {
        e.write_game_decks(decks);
    });
    enc.write_if_changed(root.is_some_and(|r| *offers == r.offers), |e| {
        e.write_game_offers(offers);
    });

    match mode {
        KeyMode::Combat => {
            enc.write_if_changed(root.is_some_and(|r| hex_tokens_match(map, &r.map)), |e| {
                e.write_usize(map.hexes.len());
                for (coord_key, hex) in &map.hexes {
                    e.write_str(coord_key);
                    e.write_slice(&hex.enemies, |e, he| e.write_hex_enemy(he));
                    e.write_option(&hex.ruins_token, |e, r| {
                        let RuinsToken {
                            token_id,
                            is_revealed,
                        } = r;
                        e.write_str(token_id.as_str());
                        e.write_bool(*is_revealed);
                    });
                }
            });
        }
        KeyMode::Turn => {
            encode_map_full(&mut enc, map, root.map(|r| &r.map));

            enc.write_if_changed(
                root.is_some_and(|r| *completed_combat == r.completed_combat),
                |e| e.write_option(completed_combat, |e, cc| e.write_completed_combat(cc)),
            );
            enc.write_game_phase(*phase);
            enc.write_bool(*darkness_fallen);
            enc.write_bool(*portal_closed);
            enc.write_u32(*round);
            enc.write_if_changed(root.is_some_and(|r| *turn_order == r.turn_order), |e| {
                e.write_slice(turn_order, |e, pid| e.write_str(pid.as_str()));
            });
            enc.write_u32(*current_player_index);
            enc.write_round_phase(*round_phase);
            enc.write_if_changed(
                root.is_some_and(|r| *available_tactics == r.available_tactics),
                |e| e.write_slice(available_tactics, |e, t| e.write_str(t.as_str())),
            );
            enc.write_if_changed(
                root.is_some_and(|r| *removed_tactics == r.removed_tactics),
                |e| e.write_slice(removed_tactics, |e, t| e.write_str(t.as_str())),
            );
            enc.write_option(dummy_player_tactic, |e, t| e.write_str(t.as_str()));
            enc.write_if_changed(
                root.is_some_and(|r| *tactics_selection_order == r.tactics_selection_order),
                |e| e.write_slice(tactics_selection_order, |e, pid| e.write_str(pid.as_str())),
            );
            enc.write_option(current_tactic_selector, |e, pid| e.write_str(pid.as_str()));
            enc.write_u32(*city_level);
            enc.write_if_changed(
                root.is_some_and(|r| cities_match(cities, &r.cities)),
                |e| {
                    e.write_usize(cities.len());
                    for (coord_key, city) in cities {
                        e.write_str(coord_key);
                        e.write_city_state(city);
                    }
                },
            );
            enc.write_if_changed(root.is_some_and(|r| *scenario_id == r.scenario_id), |e| {
                e.write_str(scenario_id.as_str());
            });
            enc.write_bool(*scenario_end_triggered);
            enc.write_option(final_turns_remaining, |e, n| e.write_u32(*n));
            enc.write_option(winning_player_id, |e, pid| e.write_str(pid.as_str()));
            enc.write_if_changed(
                root.is_some_and(|r| ruins_token_piles_eq(ruins_tokens, &r.ruins_tokens)),
                |e| e.write_ruins_token_piles(ruins_tokens),
            );
            enc.write_if_changed(
                root.is_some_and(|r| *pursuing_enemies == r.pursuing_enemies),
                |e| e.write_slice(pursuing_enemies, |e, p| e.write_pursuing_enemy(p)),
            );
            enc.write_if_changed(root.is_some_and(|r| *volkare == r.volkare), |e| {
                e.write_option(volkare, |e, v| e.write_volkare_state(v));
            });
            enc.write_if_changed(root.is_some_and(|r| *volkare_camp == r.volkare_camp), |e| {
                e.write_option(volkare_camp, |e, vc| e.write_volkare_camp(vc));
            });
            enc.write_if_changed(
                root.is_some_and(|r| *volkare_quest == r.volkare_quest),
                |e| e.write_option(volkare_quest, |e, vq| e.write_volkare_quest(vq)),
            );
            enc.write_if_changed(
                root.is_some_and(|r| *night_incantation_players == r.night_incantation_players),
                |e| {
                    e.write_usize(night_incantation_players.len());
                    for pid in night_incantation_players {
                        e.write_str(pid.as_str());
                    }
                },
            );
            enc.write_if_changed(
                root.is_some_and(|r| dummy_player_opt_eq(dummy_player, &r.dummy_player)),
                |e| e.write_option(dummy_player, |e, dp| e.write_dummy_player(dp)),
            );
            enc.write_if_changed(
                root.is_some_and(|r| ghostly_attacks_opt_eq(ghostly_attacks, &r.ghostly_attacks)),
                |e| e.write_option(ghostly_attacks, |e, ga| e.write_ghostly_attacks_state(ga)),
            );
            enc.write_option(pending_ghostly_attack, |e, pga| {
                e.write_pending_ghostly_attack_full(pga);
            });

            // Optional multiplayer/setup/variant states: 1 byte when `None` (the common path).
            enc.write_option_json(pvp_combat, "PvpCombatState");
            enc.write_option_json(pending_cooperative_assault, "CooperativeAssaultProposal");
            enc.write_option_json(cooperative_assault, "CooperativeAssaultState");
            enc.write_option_json(
                pending_cooperative_assault_end_turn,
                "CooperativeAssaultEndTurn",
            );
            enc.write_option_json(pending_volkare_attack, "PendingVolkareAttack");
            enc.write_option_json(last_volkare_attack_outcome, "VolkareAttackOutcome");
            enc.write_option_json(pending_volkare_coop, "PendingVolkareCoopState");
            enc.write_option_json(last_volkare_coop_outcome, "VolkareCoopOutcome");
            enc.write_option_json(final_score_result, "FinalScoreResult");
            enc.write_option_json(pending_action_upgrades, "ActionUpgradesState");
            enc.write_option_json(hero_auction, "HeroAuctionState");
            enc.write_option_json(initial_aa_draft, "InitialAaDraftState");

            // Standalone Turn keys encode `scenario_config` so states from games with
            // different rule configurations (e.g. `explore_cost_multiplier`) cannot alias.
            // Root-relative keys omit it because `state` and `root` share one game config.
            if root.is_none() {
                let bytes = serde_json::to_vec(scenario_config)
                    .expect("ScenarioConfig serialization must be infallible");
                enc.write_bytes(&bytes);
            }
        }
    }

    enc.into_boxed_bytes()
}

// =============================================================================
// Tests
// =============================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use crate::action_pipeline::apply_legal_action;
    use crate::legal_actions::enumerate_legal_actions;
    use crate::setup::{create_solo_game, place_initial_tiles};
    use crate::undo::UndoStack;
    use mk_data::cards::{
        CARD_DETERMINATION, CARD_MARCH, CARD_PROMISE, CARD_RAGE, CARD_STAMINA, CARD_SWIFTNESS,
        CARD_WOUND,
    };
    use mk_data::enemies::ENEMY_DIGGERS;
    use mk_data::enemy_piles::format_enemy_token_id;
    use mk_data::faction_tokens::{FIRE_GEM, ICE_SHARD, VAMPIRIC_CHALICE};
    use mk_data::skills::{
        SKILL_ARYTHEA_POLARIZATION, SKILL_ARYTHEA_RITUAL_OF_PAIN, SKILL_KRANG_ARCANE_DISGUISE,
        SKILL_KRANG_SHAMANIC_RITUAL, SKILL_NOROWAS_PRAYER_OF_WEATHER,
    };
    use mk_data::tactics::{TACTIC_EARLY_BIRD, TACTIC_RETHINK};
    use mk_types::ids::{
        CardId, CombatInstanceId, EnemyId, EnemyTokenId, FactionTokenId, ModifierId, PlayerId,
        RuinsTokenId, SkillId, TacticId,
    };
    use mk_types::legal_action::{LegalAction, TacticDecisionData};
    use mk_types::pending::{ActivePending, ChoiceResolution};
    use mk_types::state::{
        CompletedCombat, FactionLeaderState, ManaToken, ManaTokenSource, OwnedFactionToken,
        PlayerFlags,
    };

    const TEST_MOD_1: &str = "mod_1";
    const TEST_MOD_2: &str = "mod_2";
    const TEST_OTHER_PLAYER: &str = "player_1";
    const TEST_THIRD_PLAYER: &str = "player_2";
    const TEST_RUINS_1: &str = "ruins_1";
    const TEST_ENEMY_INSTANCE: &str = "enemy_0";

    fn setup_turn_state(seed: u32) -> GameState {
        let mut state = create_solo_game(seed, Hero::Arythea);
        place_initial_tiles(&mut state);
        state.round_phase = RoundPhase::PlayerTurns;
        state.players[0].hand = vec![
            CardId::from(CARD_MARCH),
            CardId::from(CARD_STAMINA),
            CardId::from(CARD_RAGE),
            CardId::from(CARD_DETERMINATION),
            CardId::from(CARD_SWIFTNESS),
        ];
        // Exclude Space Bending from the random spell offer so play_area canonicalization
        // tests only trigger Time Bending guards when explicitly configured.
        state
            .offers
            .spells
            .retain(|c| c.as_str() != CARD_SPACE_BENDING);
        state
    }

    #[test]
    fn commutative_card_plays_merge_with_identical_legal_action_indices() {
        let root = setup_turn_state(42);

        // Path A->B: play hand[0] (March), then hand[0] (Stamina, shifted from index 1).
        let mut state_ab = root.clone();
        let mut undo_ab = UndoStack::new_checkpoint_tracker();
        let epoch = state_ab.action_epoch;
        apply_legal_action(
            &mut state_ab,
            &mut undo_ab,
            0,
            &LegalAction::PlayCardBasic {
                hand_index: 0,
                card_id: CardId::from(CARD_MARCH),
            },
            epoch,
        )
        .unwrap();
        let epoch = state_ab.action_epoch;
        apply_legal_action(
            &mut state_ab,
            &mut undo_ab,
            0,
            &LegalAction::PlayCardBasic {
                hand_index: 0,
                card_id: CardId::from(CARD_STAMINA),
            },
            epoch,
        )
        .unwrap();

        // Path B->A: play hand[1] (Stamina), then hand[0] (March).
        let mut state_ba = root.clone();
        let mut undo_ba = UndoStack::new_checkpoint_tracker();
        let epoch = state_ba.action_epoch;
        apply_legal_action(
            &mut state_ba,
            &mut undo_ba,
            0,
            &LegalAction::PlayCardBasic {
                hand_index: 1,
                card_id: CardId::from(CARD_STAMINA),
            },
            epoch,
        )
        .unwrap();
        let epoch = state_ba.action_epoch;
        apply_legal_action(
            &mut state_ba,
            &mut undo_ba,
            0,
            &LegalAction::PlayCardBasic {
                hand_index: 0,
                card_id: CardId::from(CARD_MARCH),
            },
            epoch,
        )
        .unwrap();

        // Confirm play_area actually differs in insertion order before canonicalization.
        assert_ne!(state_ab.players[0].play_area, state_ba.players[0].play_area);
        assert_eq!(state_ab.players[0].hand, state_ba.players[0].hand);

        // Keys MUST match (both root-relative and standalone).
        assert_eq!(
            turn_transposition_key_with_root(&state_ab, &root),
            turn_transposition_key_with_root(&state_ba, &root),
        );
        assert_eq!(
            turn_transposition_key(&state_ab),
            turn_transposition_key(&state_ba),
        );

        // LegalActionSet MUST be 100% identical in exact index order.
        let actions_ab = enumerate_legal_actions(&state_ab, 0).actions;
        let actions_ba = enumerate_legal_actions(&state_ba, 0).actions;
        assert!(!actions_ab.is_empty());
        assert_eq!(actions_ab, actions_ba);

        // Advancing through `EndTurn` on both paths must preserve next-turn hand, deck,
        // source, RNG, and LegalActionSet order when no order-sensitive consumer applies.
        let epoch_ab = state_ab.action_epoch;
        apply_legal_action(&mut state_ab, &mut undo_ab, 0, &LegalAction::EndTurn, epoch_ab)
            .unwrap();
        let epoch_ba = state_ba.action_epoch;
        apply_legal_action(&mut state_ba, &mut undo_ba, 0, &LegalAction::EndTurn, epoch_ba)
            .unwrap();
        assert_eq!(state_ab.players[0].hand, state_ba.players[0].hand);
        assert_eq!(state_ab.players[0].deck, state_ba.players[0].deck);
        assert_eq!(state_ab.source.dice, state_ba.source.dice);
        assert_eq!(state_ab.rng, state_ba.rng);
        assert_eq!(
            enumerate_legal_actions(&state_ab, 0).actions,
            enumerate_legal_actions(&state_ba, 0).actions,
        );
    }

    #[test]
    fn hand_order_swap_always_produces_distinct_turn_keys() {
        let mut state_ab = setup_turn_state(7);
        state_ab.players[0].hand = vec![CardId::from(CARD_MARCH), CardId::from(CARD_PROMISE)];
        let mut state_ba = state_ab.clone();
        state_ba.players[0].hand = vec![CardId::from(CARD_PROMISE), CardId::from(CARD_MARCH)];

        // Root-relative combat key sorts hand here (no Stout Resolve, no active pending),
        // confirming TurnTranspositionKey intentionally diverges from combat DFS sorting.
        assert_eq!(
            combat_transposition_key_with_root(&state_ab, &state_ab),
            combat_transposition_key_with_root(&state_ba, &state_ab),
        );

        // TurnTranspositionKey MUST distinguish swapped hands in BOTH root-relative and standalone forms.
        assert_ne!(
            turn_transposition_key_with_root(&state_ab, &state_ab),
            turn_transposition_key_with_root(&state_ba, &state_ab),
            "swapped hand order must produce distinct root-relative TurnTranspositionKey"
        );
        assert_ne!(
            turn_transposition_key(&state_ab),
            turn_transposition_key(&state_ba),
            "swapped hand order must produce distinct standalone TurnTranspositionKey"
        );

        // Verify LegalActionSet actually differs at hand_index=0.
        assert_ne!(
            enumerate_legal_actions(&state_ab, 0).actions,
            enumerate_legal_actions(&state_ba, 0).actions
        );
    }

    #[test]
    fn pure_mana_canonicalizes_unrestricted_but_preserves_restricted_immediate_and_pending() {
        let root = setup_turn_state(19);
        let red = ManaToken {
            color: ManaColor::Red,
            source: ManaTokenSource::Die,
            cannot_power_spells: false,
        };
        let blue = ManaToken {
            color: ManaColor::Blue,
            source: ManaTokenSource::Effect,
            cannot_power_spells: false,
        };

        // 1. Unrestricted tokens with no active pending canonicalize across order.
        let mut unres_a = root.clone();
        unres_a.players[0].pure_mana = vec![red.clone(), blue.clone()];
        let mut unres_b = root.clone();
        unres_b.players[0].pure_mana = vec![blue.clone(), red.clone()];
        assert_eq!(
            turn_transposition_key_with_root(&unres_a, &root),
            turn_transposition_key_with_root(&unres_b, &root),
        );

        // 2. Restricted (`cannot_power_spells`) tokens must NOT lose restriction or order.
        let red_restricted = ManaToken {
            color: ManaColor::Red,
            source: ManaTokenSource::Die,
            cannot_power_spells: true,
        };
        let mut res_a = root.clone();
        res_a.players[0].pure_mana = vec![red_restricted.clone(), blue.clone()];
        let mut res_b = root.clone();
        res_b.players[0].pure_mana = vec![blue.clone(), red_restricted.clone()];
        assert_ne!(
            turn_transposition_key_with_root(&unres_a, &root),
            turn_transposition_key_with_root(&res_a, &root),
            "restricted token must not alias unrestricted token of same color"
        );
        assert_ne!(
            turn_transposition_key_with_root(&res_a, &root),
            turn_transposition_key_with_root(&res_b, &root),
            "restricted pure_mana must preserve order"
        );

        // 3. Immediate-spend tokens must NOT lose source restriction or order.
        let red_immediate = ManaToken {
            color: ManaColor::Red,
            source: ManaTokenSource::Immediate,
            cannot_power_spells: false,
        };
        let mut imm_a = root.clone();
        imm_a.players[0].pure_mana = vec![red_immediate.clone(), blue.clone()];
        let mut imm_b = root.clone();
        imm_b.players[0].pure_mana = vec![blue.clone(), red_immediate];
        assert_ne!(
            turn_transposition_key_with_root(&unres_a, &root),
            turn_transposition_key_with_root(&imm_a, &root),
            "immediate token must not alias normal token of same color"
        );
        assert_ne!(
            turn_transposition_key_with_root(&imm_a, &root),
            turn_transposition_key_with_root(&imm_b, &root),
            "immediate-spend pure_mana must preserve order"
        );

        // 4. Active pending preserves both pure_mana and play_area order.
        let mut pend_a = root.clone();
        pend_a.players[0].pure_mana = vec![red.clone(), blue.clone()];
        pend_a.players[0].play_area = vec![CardId::from(CARD_MARCH), CardId::from(CARD_RAGE)];
        pend_a.players[0].pending.active = Some(ActivePending::Choice(mk_types::pending::PendingChoice {
            card_id: Some(CardId::from(CARD_MARCH)),
            skill_id: None,
            unit_instance_id: None,
            options: Vec::new(),
            continuation: Vec::new(),
            movement_bonus_applied: false,
            resolution: ChoiceResolution::Standard,
        }));
        let mut pend_mana_swap = pend_a.clone();
        pend_mana_swap.players[0].pure_mana = vec![blue, red];
        assert_ne!(
            turn_transposition_key_with_root(&pend_a, &root),
            turn_transposition_key_with_root(&pend_mana_swap, &root),
            "active pending must preserve pure_mana order"
        );
        let mut pend_play_swap = pend_a.clone();
        pend_play_swap.players[0].play_area =
            vec![CardId::from(CARD_RAGE), CardId::from(CARD_MARCH)];
        assert_ne!(
            turn_transposition_key_with_root(&pend_a, &root),
            turn_transposition_key_with_root(&pend_play_swap, &root),
            "active pending must preserve play_area order"
        );
    }

    #[test]
    fn turn_key_omits_ephemeral_counters_and_strips_modifier_ids() {
        let root = setup_turn_state(23);
        let mut mutated = root.clone();
        mutated.action_epoch += 99;
        mutated.next_instance_counter += 42;
        mutated.event_buffer.push(mk_types::events::GameEvent::TurnEnded {
            player_id: root.players[0].id.clone(),
        });
        assert_eq!(
            turn_transposition_key_with_root(&root, &root),
            turn_transposition_key_with_root(&mutated, &root),
        );

        // Two order-independent modifiers inserted in swapped order with swapped synthetic IDs.
        let pid = root.players[0].id.clone();
        let make_mod = |id: &str, rule| ActiveModifier {
            id: ModifierId::from(id),
            source: ModifierSource::Card {
                card_id: CardId::from(CARD_MARCH),
                player_id: pid.clone(),
            },
            duration: ModifierDuration::Turn,
            scope: ModifierScope::SelfScope,
            effect: ModifierEffect::RuleOverride { rule },
            created_at_round: 1,
            created_by_player_id: pid.clone(),
        };
        let mut mod_ab = root.clone();
        mod_ab.active_modifiers = vec![
            make_mod(TEST_MOD_1, mk_types::modifier::RuleOverride::IgnoreFortification),
            make_mod(TEST_MOD_2, mk_types::modifier::RuleOverride::IgnoreReputation),
        ];
        let mut mod_ba = root.clone();
        mod_ba.active_modifiers = vec![
            make_mod(TEST_MOD_1, mk_types::modifier::RuleOverride::IgnoreReputation),
            make_mod(TEST_MOD_2, mk_types::modifier::RuleOverride::IgnoreFortification),
        ];
        assert_eq!(
            turn_transposition_key_with_root(&mod_ab, &root),
            turn_transposition_key_with_root(&mod_ba, &root),
        );
    }

    #[test]
    fn turn_key_distinguishes_all_overworld_fields() {
        let root = setup_turn_state(31);
        let root_key_rel = turn_transposition_key_with_root(&root, &root);
        let root_key_abs = turn_transposition_key(&root);

        let assert_distinct = |label: &str, mutate: &dyn Fn(&mut GameState)| {
            let mut other = root.clone();
            mutate(&mut other);
            assert_ne!(
                turn_transposition_key_with_root(&other, &root),
                root_key_rel,
                "root-relative TurnTranspositionKey aliased on {label}"
            );
            assert_ne!(
                turn_transposition_key(&other),
                root_key_abs,
                "standalone TurnTranspositionKey aliased on {label}"
            );
        };

        // Player overworld fields
        assert_distinct("player.position", &|s| {
            s.players[0].position = Some(HexCoord::new(1, 0));
        });
        assert_distinct("player.turn_move_history", &|s| {
            s.players[0].turn_move_history.push(HexCoord::new(0, 0));
        });
        assert_distinct("player.last_move_from", &|s| {
            s.players[0].last_move_from = Some(HexCoord::new(0, 0));
        });
        assert_distinct("player.pending_incantation_crystal_rolls", &|s| {
            s.players[0].pending_incantation_crystal_rolls = 2;
        });
        assert_distinct("player.drafted_aa_cards", &|s| {
            s.players[0].drafted_aa_cards.push(CardId::from(CARD_MARCH));
        });
        assert_distinct("player.pending_drafted_aa_insert", &|s| {
            s.players[0].pending_drafted_aa_insert = true;
        });
        assert_distinct("player.blitz_bonus_level", &|s| {
            s.players[0].blitz_bonus_level = s.players[0].level + 1;
        });

        // Map hexes: shield tokens, isolated site field mutations (unmasked), tile deck, walls
        let first_hex_key = root.map.hexes.keys().next().unwrap().clone();
        assert_distinct("map.hexes shield_tokens", &|s| {
            s.map
                .hexes
                .get_mut(&first_hex_key)
                .unwrap()
                .shield_tokens
                .push(s.players[0].id.clone());
        });
        // Start from a state that already has an unconquered Keep so flipping individual Site
        // fields is never masked by None -> Some.
        let mut keep_base = root.clone();
        keep_base.map.hexes.get_mut(&first_hex_key).unwrap().site = Some(Site {
            site_type: SiteType::Keep,
            owner: None,
            is_conquered: false,
            is_burned: false,
            is_secret: false,
            city_color: None,
            mine_color: None,
            deep_mine_colors: None,
        });
        let keep_rel = turn_transposition_key_with_root(&keep_base, &keep_base);
        let keep_abs = turn_transposition_key(&keep_base);
        for (label, mutate_site) in [
            ("site.is_conquered", (|site: &mut Site| site.is_conquered = true) as fn(&mut Site)),
            (
                "site.owner",
                (|site: &mut Site| site.owner = Some(PlayerId::from(TEST_OTHER_PLAYER)))
                    as fn(&mut Site),
            ),
            ("site.is_burned", (|site: &mut Site| site.is_burned = true) as fn(&mut Site)),
        ] {
            let mut mutated = keep_base.clone();
            mutate_site(
                mutated
                    .map
                    .hexes
                    .get_mut(&first_hex_key)
                    .unwrap()
                    .site
                    .as_mut()
                    .unwrap(),
            );
            assert_ne!(
                turn_transposition_key_with_root(&mutated, &keep_base),
                keep_rel,
                "root-relative key aliased on {label}"
            );
            assert_ne!(
                turn_transposition_key(&mutated),
                keep_abs,
                "standalone key aliased on {label}"
            );
        }

        assert_distinct("map.tile_deck.countryside", &|s| {
            s.map.tile_deck.countryside.pop();
        });
        assert_distinct("map.walls", &|s| {
            s.map
                .walls
                .insert(HexEdge::new(HexCoord::new(0, 0), HexCoord::new(1, 0)));
        });

        // Cities & city_level
        assert_distinct("cities", &|s| {
            s.cities.insert(
                HexCoord::new(3, -2).key(),
                CityState {
                    color: BasicManaColor::Blue,
                    garrison: vec![EnemyId::from(ENEMY_DIGGERS)],
                    level: 5,
                    secondary_color: None,
                    partner_coord: None,
                },
            );
        });
        assert_distinct("city_level", &|s| {
            s.city_level += 1;
        });

        // Round, phase, round_phase, tactics, scenario end
        assert_distinct("phase", &|s| {
            s.phase = GamePhase::End;
        });
        assert_distinct("round", &|s| {
            s.round += 1;
        });
        assert_distinct("round_phase", &|s| {
            s.round_phase = RoundPhase::TacticsSelection;
        });
        assert_distinct("darkness_fallen", &|s| {
            s.darkness_fallen = true;
        });
        assert_distinct("portal_closed", &|s| {
            s.portal_closed = true;
        });
        assert_distinct("available_tactics", &|s| {
            s.available_tactics.push(TacticId::from(TACTIC_EARLY_BIRD));
        });
        assert_distinct("removed_tactics", &|s| {
            s.removed_tactics.push(TacticId::from(TACTIC_RETHINK));
        });
        assert_distinct("scenario_end_triggered", &|s| {
            s.scenario_end_triggered = true;
        });
        assert_distinct("final_turns_remaining", &|s| {
            s.final_turns_remaining = Some(1);
        });

        // Ruins tokens, pursuing enemies, Volkare, night incantation, dummy player
        assert_distinct("ruins_tokens", &|s| {
            s.ruins_tokens.discard.push(RuinsTokenId::from(TEST_RUINS_1));
        });
        let diggers_tok = format_enemy_token_id(ENEMY_DIGGERS, 1);
        assert_distinct("pursuing_enemies", &|s| {
            s.pursuing_enemies.push(PursuingEnemy {
                id: 1,
                token_id: EnemyTokenId::from(diggers_tok.as_str()),
                enemy_id: EnemyId::from(ENEMY_DIGGERS),
                color: EnemyColor::Green,
                target_player_id: s.players[0].id.clone(),
                coord: HexCoord::new(1, 0),
                is_flipped: false,
                rampaging_type: None,
                from_setup_tile: false,
            });
        });
        assert_distinct("volkare", &|s| {
            s.volkare = Some(VolkareState {
                position: Some(HexCoord::new(2, -1)),
                movement_mode: VolkareMovementMode::Moving,
                mana_die: ManaColor::Red,
                selected_tactic: None,
                round_order_token_flipped: false,
                is_defeated: false,
                army: None,
                deed_deck: Vec::new(),
                deed_discard: Vec::new(),
                indecisive_unit_marks: Vec::new(),
                extra_hero_skills: Vec::new(),
                slowdown_kills: 0,
                pending_turn: None,
            });
        });
        assert_distinct("volkare_camp", &|s| {
            s.volkare_camp = Some(VolkareCampState {
                coord: HexCoord::new(3, -2),
                level: 5,
                is_conquered: false,
                pursued_hexes: BTreeMap::new(),
            });
        });
        assert_distinct("night_incantation_players", &|s| {
            s.night_incantation_players
                .insert(s.players[0].id.clone());
        });
        assert_distinct("dummy_player.current_turn_index", &|s| {
            s.dummy_player
                .as_mut()
                .expect("solo game must have dummy_player")
                .current_turn_index += 1;
        });

        // Faction leader Turn-only fields (`position` and `initial_level`) tested from an
        // existing FactionLeaderState so map insertion doesn't mask them.
        let mut leader_base = root.clone();
        leader_base.faction_leaders.insert(
            Faction::Elementalist,
            FactionLeaderState {
                faction: Faction::Elementalist,
                initial_level: 5,
                current_level: 5,
                marked_levels: BTreeMap::new(),
                position: Some(HexCoord::new(1, -1)),
                defeated: false,
            },
        );
        let mut leader_moved = leader_base.clone();
        leader_moved
            .faction_leaders
            .get_mut(&Faction::Elementalist)
            .unwrap()
            .position = Some(HexCoord::new(2, -1));
        assert_ne!(
            turn_transposition_key_with_root(&leader_base, &leader_base),
            turn_transposition_key_with_root(&leader_moved, &leader_base),
            "TurnTranspositionKey must distinguish faction leader position"
        );
        let mut leader_init_lvl = leader_base.clone();
        leader_init_lvl
            .faction_leaders
            .get_mut(&Faction::Elementalist)
            .unwrap()
            .initial_level = 6;
        assert_ne!(
            turn_transposition_key_with_root(&leader_base, &leader_base),
            turn_transposition_key_with_root(&leader_init_lvl, &leader_base),
            "TurnTranspositionKey must distinguish faction leader initial_level"
        );

        // Root-relative turn key must stay significantly smaller than standalone key
        // because unchanged map/decks/offers/piles elide to 1-byte tags.
        assert!(
            root_key_rel.encoded_len() < root_key_abs.encoded_len(),
            "root-relative turn key ({}B) should be smaller than standalone key ({}B)",
            root_key_rel.encoded_len(),
            root_key_abs.encoded_len()
        );

        // Multi-player non-aliasing: distinct second player state must not alias.
        let mut mp_a = root.clone();
        let mut p1 = root.players[0].clone();
        p1.id = PlayerId::from(TEST_OTHER_PLAYER);
        mp_a.players.push(p1);
        let mut mp_b = mp_a.clone();
        mp_b.players[1].fame += 5;
        assert_ne!(
            turn_transposition_key_with_root(&mp_a, &mp_a),
            turn_transposition_key_with_root(&mp_b, &mp_a),
        );
    }

    #[test]
    fn turn_key_preserves_order_of_legal_action_enumerated_collections() {
        // 1. flipped_skills order drives `LegalAction::FlipSkillBack` index order (Krang).
        let mut flip_a = setup_turn_state(41);
        flip_a.players[0].hero = Hero::Krang;
        flip_a.players[0].skills = vec![
            SkillId::from(SKILL_KRANG_SHAMANIC_RITUAL),
            SkillId::from(SKILL_KRANG_ARCANE_DISGUISE),
        ];
        flip_a.players[0].crystals.green = 1;
        flip_a.players[0].skill_flip_state.flipped_skills = vec![
            SkillId::from(SKILL_KRANG_SHAMANIC_RITUAL),
            SkillId::from(SKILL_KRANG_ARCANE_DISGUISE),
        ];
        let mut flip_b = flip_a.clone();
        flip_b.players[0].skill_flip_state.flipped_skills.reverse();
        assert_ne!(
            enumerate_legal_actions(&flip_a, 0).actions,
            enumerate_legal_actions(&flip_b, 0).actions,
            "flipped_skills order must affect LegalAction::FlipSkillBack indices"
        );
        assert_ne!(
            turn_transposition_key_with_root(&flip_a, &flip_a),
            turn_transposition_key_with_root(&flip_b, &flip_a),
        );

        // 2. interactive_skill_center order drives `LegalAction::ReturnInteractiveSkill` order.
        let mut center_a = setup_turn_state(43);
        center_a.turn_number = 2;
        let pid = center_a.players[0].id.clone();
        center_a.interactive_skill_center = vec![
            InteractiveSkillPlacement {
                skill_id: SkillId::from(SKILL_NOROWAS_PRAYER_OF_WEATHER),
                owner_id: pid.clone(),
                placement_turn: 1,
                payload: InteractiveSkillPayload::PrayerOfWeather,
            },
            InteractiveSkillPlacement {
                skill_id: SkillId::from(SKILL_ARYTHEA_RITUAL_OF_PAIN),
                owner_id: pid.clone(),
                placement_turn: 1,
                payload: InteractiveSkillPayload::RitualOfPain,
            },
        ];
        let mut center_b = center_a.clone();
        center_b.interactive_skill_center.reverse();
        assert_ne!(
            enumerate_legal_actions(&center_a, 0).actions,
            enumerate_legal_actions(&center_b, 0).actions,
            "interactive_skill_center order must affect ReturnInteractiveSkill indices"
        );
        assert_ne!(
            turn_transposition_key_with_root(&center_a, &center_a),
            turn_transposition_key_with_root(&center_b, &center_a),
        );

        // 3. InfluenceToBlockConversion modifier order drives `ConvertInfluenceToBlock` order.
        let mut itb_a = setup_turn_state(45);
        itb_a.players[0].influence_points = 4;
        itb_a.combat = Some(Box::new(CombatState {
            phase: CombatPhase::Block,
            enemies: vec![CombatEnemy {
                instance_id: CombatInstanceId::from(TEST_ENEMY_INSTANCE),
                enemy_id: EnemyId::from(ENEMY_DIGGERS),
                is_blocked: false,
                is_defeated: false,
                damage_assigned: false,
                is_required_for_conquest: true,
                summoned_by_instance_id: None,
                is_summoner_hidden: false,
                attacks_blocked: vec![false],
                attacks_damage_assigned: vec![false],
                attacks_cancelled: vec![false],
                origin: CombatEnemyOrigin::EncounterOnly { token_id: None },
            }],
            ..CombatState::default()
        }));
        let make_itb = |id: &str, element| ActiveModifier {
            id: ModifierId::from(id),
            source: ModifierSource::Card {
                card_id: CardId::from(CARD_PROMISE),
                player_id: pid.clone(),
            },
            duration: ModifierDuration::Turn,
            scope: ModifierScope::SelfScope,
            effect: ModifierEffect::InfluenceToBlockConversion {
                cost_per_point: 1,
                element,
            },
            created_at_round: 1,
            created_by_player_id: pid.clone(),
        };
        itb_a.active_modifiers = vec![
            make_itb(TEST_MOD_1, None),
            make_itb(TEST_MOD_2, Some(Element::Fire)),
        ];
        let mut itb_b = itb_a.clone();
        itb_b.active_modifiers.reverse();
        assert_ne!(
            enumerate_legal_actions(&itb_a, 0).actions,
            enumerate_legal_actions(&itb_b, 0).actions,
            "InfluenceToBlockConversion order must affect ConvertInfluenceToBlock indices"
        );
        assert_ne!(
            turn_transposition_key_with_root(&itb_a, &itb_a),
            turn_transposition_key_with_root(&itb_b, &itb_a),
        );

        // 4. SidewaysValue tie-breaking favors first matching modifier in active_modifiers.
        let make_sw = |id: &str, for_card_types| ActiveModifier {
            id: ModifierId::from(id),
            source: ModifierSource::Card {
                card_id: CardId::from(CARD_MARCH),
                player_id: pid.clone(),
            },
            duration: ModifierDuration::Turn,
            scope: ModifierScope::SelfScope,
            effect: ModifierEffect::SidewaysValue {
                new_value: 2,
                for_wounds: false,
                condition: None,
                mana_color: None,
                for_card_types,
                activation_group: None,
            },
            created_at_round: 1,
            created_by_player_id: pid.clone(),
        };
        let mut sw_a = setup_turn_state(47);
        sw_a.active_modifiers = vec![
            make_sw(TEST_MOD_1, vec![]),
            make_sw(TEST_MOD_2, vec![mk_types::enums::DeedCardType::BasicAction]),
        ];
        let mut sw_b = sw_a.clone();
        sw_b.active_modifiers.reverse();
        assert_ne!(
            turn_transposition_key_with_root(&sw_a, &sw_a),
            turn_transposition_key_with_root(&sw_b, &sw_a),
        );

        // 5. pending_source_opening_returns order determines rposition settlement order.
        let mut so_a = setup_turn_state(49);
        so_a.pending_source_opening_returns = vec![
            ReturnedSourceOpening {
                owner_id: PlayerId::from(TEST_OTHER_PLAYER),
                returning_player_id: pid.clone(),
                used_die_count_at_return: 1,
            },
            ReturnedSourceOpening {
                owner_id: PlayerId::from(TEST_THIRD_PLAYER),
                returning_player_id: pid,
                used_die_count_at_return: 2,
            },
        ];
        let mut so_b = so_a.clone();
        so_b.pending_source_opening_returns.reverse();
        assert_ne!(
            turn_transposition_key_with_root(&so_a, &so_a),
            turn_transposition_key_with_root(&so_b, &so_a),
        );
    }

    #[test]
    fn turn_key_distinguishes_completed_combat_for_vampiric_chalice() {
        let mut state_zero = setup_turn_state(51);
        state_zero.players[0].hand.push(CardId::from(CARD_WOUND));
        state_zero.players[0]
            .flags
            .insert(PlayerFlags::HAS_COMBATTED_THIS_TURN);
        state_zero.players[0].faction_tokens.push(OwnedFactionToken {
            token_id: FactionTokenId::from(VAMPIRIC_CHALICE),
            acquired_this_turn: false,
        });
        state_zero.completed_combat = Some(CompletedCombat {
            victory: false,
            enemies_defeated: 0,
            fame_gained: 0,
            wounds_taken: 1,
            knocked_out: false,
            volkare_outcome: None,
        });

        let mut state_one = state_zero.clone();
        state_one.completed_combat.as_mut().unwrap().enemies_defeated = 1;

        let actions_zero = enumerate_legal_actions(&state_zero, 0).actions;
        let actions_one = enumerate_legal_actions(&state_one, 0).actions;
        let uses_chalice = |actions: &[LegalAction]| {
            actions.iter().any(|a| {
                matches!(
                    a,
                    LegalAction::UseFactionToken { token_id, .. }
                        if token_id.as_str() == VAMPIRIC_CHALICE
                )
            })
        };
        assert!(!uses_chalice(&actions_zero));
        assert!(uses_chalice(&actions_one));

        assert_ne!(
            turn_transposition_key_with_root(&state_zero, &state_zero),
            turn_transposition_key_with_root(&state_one, &state_zero),
            "TurnTranspositionKey must distinguish completed_combat for Vampiric Chalice"
        );
        assert_ne!(
            turn_transposition_key(&state_zero),
            turn_transposition_key(&state_one),
        );
    }

    #[test]
    fn turn_key_preserves_pure_mana_order_when_polarization_is_usable() {
        let mut base = setup_turn_state(53);
        let pol = SkillId::from(SKILL_ARYTHEA_POLARIZATION);
        base.players[0].skills = vec![pol.clone()];
        let red = ManaToken {
            color: ManaColor::Red,
            source: ManaTokenSource::Die,
            cannot_power_spells: false,
        };
        let blue = ManaToken {
            color: ManaColor::Blue,
            source: ManaTokenSource::Effect,
            cannot_power_spells: false,
        };

        let mut state_rb = base.clone();
        state_rb.players[0].pure_mana = vec![red.clone(), blue.clone()];
        let mut state_br = base.clone();
        state_br.players[0].pure_mana = vec![blue, red];

        // Polarization builds PendingChoice options in pure_mana Vec order, so keys stay distinct.
        assert_ne!(
            turn_transposition_key_with_root(&state_rb, &base),
            turn_transposition_key_with_root(&state_br, &base),
        );

        // Once Polarization is on cooldown, pure_mana order is safe to canonicalize again.
        state_rb.players[0].skill_cooldowns.used_this_turn.push(pol.clone());
        state_br.players[0].skill_cooldowns.used_this_turn.push(pol);
        assert_eq!(
            turn_transposition_key_with_root(&state_rb, &base),
            turn_transposition_key_with_root(&state_br, &base),
        );
    }

    #[test]
    fn faction_tokens_root_relative_matches_canonical_order() {
        let tok_fire = OwnedFactionToken {
            token_id: FactionTokenId::from(FIRE_GEM),
            acquired_this_turn: false,
        };
        let tok_ice = OwnedFactionToken {
            token_id: FactionTokenId::from(ICE_SHARD),
            acquired_this_turn: false,
        };
        let mut root = setup_turn_state(59);
        // Deliberately unsorted in root ([ice_shard, fire_gem]).
        root.players[0].faction_tokens = vec![tok_ice.clone(), tok_fire.clone()];
        let mut swapped = root.clone();
        swapped.players[0].faction_tokens = vec![tok_fire, tok_ice];

        assert_eq!(
            turn_transposition_key(&root),
            turn_transposition_key(&swapped),
        );
        assert_eq!(
            turn_transposition_key_with_root(&root, &root),
            turn_transposition_key_with_root(&swapped, &root),
            "root-relative key must agree with standalone key for permuted faction_tokens"
        );
    }

    #[test]
    fn combat_enemy_origin_distinguishes_faction_leader_and_incantation() {
        let base = setup_turn_state(61);
        let make_combat =
            |origin, paid_heroes_assault_influence, declared_attack_targets| {
                let mut s = base.clone();
                s.combat = Some(Box::new(CombatState {
                    enemies: vec![CombatEnemy {
                        instance_id: CombatInstanceId::from(TEST_ENEMY_INSTANCE),
                        enemy_id: EnemyId::from(ENEMY_DIGGERS),
                        is_blocked: false,
                        is_defeated: false,
                        damage_assigned: false,
                        is_required_for_conquest: true,
                        summoned_by_instance_id: None,
                        is_summoner_hidden: false,
                        attacks_blocked: vec![false],
                        attacks_damage_assigned: vec![false],
                        attacks_cancelled: vec![false],
                        origin,
                    }],
                    units_allowed: false,
                    fame_multiplier: 0,
                    paid_heroes_assault_influence,
                    declared_attack_targets,
                    ..CombatState::default()
                }));
                s
            };
        // Payload-aligned pair: after the shared leader ID string, `FactionLeader` writes
        // `[level=1, hex_coord=None(0)]` plus all-zero fields through `paid_heroes=true(1),
        // declared_attack_targets=None(0)`; `Incantation` writes `[color=Red(1)]` plus the same
        // all-zero run through `paid_heroes=false(0), declared_attack_targets=Some([])(1, 0)`.
        // Every serialized byte matches EXCEPT the origin discriminant (`7` vs `8`), so reverting
        // `Incantation`'s tag back to `7` causes an exact byte-for-byte key collision.
        let leader = make_combat(
            CombatEnemyOrigin::FactionLeader {
                faction: Faction::Elementalist,
                level: 1,
                hex_coord: None,
            },
            true,
            None,
        );
        let incantation = make_combat(
            CombatEnemyOrigin::Incantation {
                token_id: EnemyTokenId::from(mk_data::faction_leaders::leader_id_for_faction(
                    Faction::Elementalist,
                )),
                color: EnemyColor::Red,
            },
            false,
            Some(Vec::new()),
        );
        let combat_leader = combat_transposition_key(&leader);
        let combat_incantation = combat_transposition_key(&incantation);
        assert_eq!(
            combat_leader.encoded_len(),
            combat_incantation.encoded_len(),
            "fixture must align byte lengths so only the origin discriminant distinguishes keys"
        );
        assert_ne!(combat_leader, combat_incantation);

        let turn_leader = turn_transposition_key(&leader);
        let turn_incantation = turn_transposition_key(&incantation);
        assert_eq!(
            turn_leader.encoded_len(),
            turn_incantation.encoded_len(),
            "fixture must align byte lengths in Turn mode too"
        );
        assert_ne!(turn_leader, turn_incantation);
    }

    #[test]
    fn play_area_order_preserved_when_observable_at_end_turn() {
        let play_two = |root: &GameState, first_idx: usize, first_card: &str, second_card: &str| {
            let mut s = root.clone();
            let mut undo = UndoStack::new_checkpoint_tracker();
            let epoch = s.action_epoch;
            apply_legal_action(
                &mut s,
                &mut undo,
                0,
                &LegalAction::PlayCardBasic {
                    hand_index: first_idx,
                    card_id: CardId::from(first_card),
                },
                epoch,
            )
            .unwrap();
            let epoch = s.action_epoch;
            apply_legal_action(
                &mut s,
                &mut undo,
                0,
                &LegalAction::PlayCardBasic {
                    hand_index: 0,
                    card_id: CardId::from(second_card),
                },
                epoch,
            )
            .unwrap();
            (s, undo)
        };

        // 1. Time Bending active: EndTurn returns `play_area` to hand in play order, so
        // `[March, Stamina]` and `[Stamina, March]` produce different next-turn hands and
        // MUST NOT merge.
        let mut tb_root = setup_turn_state(71);
        tb_root.active_modifiers.push(ActiveModifier {
            id: ModifierId::from(TEST_MOD_1),
            source: ModifierSource::Card {
                card_id: CardId::from(CARD_SPACE_BENDING),
                player_id: tb_root.players[0].id.clone(),
            },
            duration: ModifierDuration::Turn,
            scope: ModifierScope::SelfScope,
            effect: ModifierEffect::RuleOverride {
                rule: RuleOverride::TimeBendingActive,
            },
            created_at_round: 1,
            created_by_player_id: tb_root.players[0].id.clone(),
        });
        let (mut tb_ab, mut undo_ab) = play_two(&tb_root, 0, CARD_MARCH, CARD_STAMINA);
        let (mut tb_ba, mut undo_ba) = play_two(&tb_root, 1, CARD_STAMINA, CARD_MARCH);
        assert_ne!(
            turn_transposition_key_with_root(&tb_ab, &tb_root),
            turn_transposition_key_with_root(&tb_ba, &tb_root),
            "Time Bending active must preserve play_area order"
        );
        assert_ne!(
            turn_transposition_key(&tb_ab),
            turn_transposition_key(&tb_ba),
        );
        let epoch_ab = tb_ab.action_epoch;
        apply_legal_action(&mut tb_ab, &mut undo_ab, 0, &LegalAction::EndTurn, epoch_ab).unwrap();
        let epoch_ba = tb_ba.action_epoch;
        apply_legal_action(&mut tb_ba, &mut undo_ba, 0, &LegalAction::EndTurn, epoch_ba).unwrap();
        assert_ne!(
            tb_ab.players[0].hand, tb_ba.players[0].hand,
            "Time Bending EndTurn returns played cards in play_area order"
        );
        assert_ne!(
            enumerate_legal_actions(&tb_ab, 0).actions,
            enumerate_legal_actions(&tb_ba, 0).actions,
        );

        // 2. Space Bending still in hand (playable later this turn) also preserves play_area order.
        let mut sb_root = setup_turn_state(72);
        sb_root.players[0].hand.push(CardId::from(CARD_SPACE_BENDING));
        let (sb_ab, _) = play_two(&sb_root, 0, CARD_MARCH, CARD_STAMINA);
        let (sb_ba, _) = play_two(&sb_root, 1, CARD_STAMINA, CARD_MARCH);
        assert_ne!(
            turn_transposition_key_with_root(&sb_ab, &sb_root),
            turn_transposition_key_with_root(&sb_ba, &sb_root),
            "Space Bending in hand must preserve play_area order"
        );

        // 2b. Space Bending in the spell offer (playable via Tome of All Spells / Magic Talent)
        // also preserves play_area order.
        let mut sbo_root = setup_turn_state(75);
        sbo_root.offers.spells.push(CardId::from(CARD_SPACE_BENDING));
        let (sbo_ab, _) = play_two(&sbo_root, 0, CARD_MARCH, CARD_STAMINA);
        let (sbo_ba, _) = play_two(&sbo_root, 1, CARD_STAMINA, CARD_MARCH);
        assert_ne!(
            turn_transposition_key_with_root(&sbo_ab, &sbo_root),
            turn_transposition_key_with_root(&sbo_ba, &sbo_root),
            "Space Bending in spell offer must preserve play_area order"
        );

        // 3. Long Night unflipped: keep 1 card in `deck` so `deck.is_empty()` is false before
        // `EndTurn` (unmasking the `TACTIC_LONG_NIGHT` guard). Drawing that 1 card still leaves
        // hand below limit (4 < 5), emptying the deck and triggering `LongNightActivate`, which
        // shuffles `discard` (after appending `play_area`) with `state.rng`.
        let mut ln_root = setup_turn_state(73);
        ln_root.players[0].selected_tactic = Some(TacticId::from(TACTIC_LONG_NIGHT));
        ln_root.players[0].deck = vec![CardId::from(CARD_DETERMINATION)];
        ln_root.players[0].discard = vec![CardId::from(CARD_PROMISE), CardId::from(CARD_WOUND)];
        let (mut ln_ab, mut ln_undo_ab) = play_two(&ln_root, 0, CARD_MARCH, CARD_STAMINA);
        let (mut ln_ba, mut ln_undo_ba) = play_two(&ln_root, 1, CARD_STAMINA, CARD_MARCH);
        assert!(!ln_ab.players[0].deck.is_empty());
        assert_ne!(
            turn_transposition_key_with_root(&ln_ab, &ln_root),
            turn_transposition_key_with_root(&ln_ba, &ln_root),
            "unflipped Long Night must preserve play_area order even with non-empty deck"
        );
        let epoch_ab = ln_ab.action_epoch;
        apply_legal_action(
            &mut ln_ab,
            &mut ln_undo_ab,
            0,
            &LegalAction::EndTurn,
            epoch_ab,
        )
        .unwrap();
        let epoch_ba = ln_ba.action_epoch;
        apply_legal_action(
            &mut ln_ba,
            &mut ln_undo_ba,
            0,
            &LegalAction::EndTurn,
            epoch_ba,
        )
        .unwrap();
        let epoch_ab = ln_ab.action_epoch;
        apply_legal_action(
            &mut ln_ab,
            &mut ln_undo_ab,
            0,
            &LegalAction::ResolveTacticDecision {
                data: TacticDecisionData::LongNightActivate,
            },
            epoch_ab,
        )
        .unwrap();
        let epoch_ba = ln_ba.action_epoch;
        apply_legal_action(
            &mut ln_ba,
            &mut ln_undo_ba,
            0,
            &LegalAction::ResolveTacticDecision {
                data: TacticDecisionData::LongNightActivate,
            },
            epoch_ba,
        )
        .unwrap();
        assert!(
            ln_ab.players[0].hand != ln_ba.players[0].hand
                || ln_ab.players[0].deck != ln_ba.players[0].deck,
            "Long Night shuffle must observe play_area order"
        );

        // 4. Announced end-of-round preserves play_area order for round-reset shuffle.
        let mut eor_root = setup_turn_state(74);
        eor_root.end_of_round_announced_by = Some(eor_root.players[0].id.clone());
        let (eor_ab, _) = play_two(&eor_root, 0, CARD_MARCH, CARD_STAMINA);
        let (eor_ba, _) = play_two(&eor_root, 1, CARD_STAMINA, CARD_MARCH);
        assert_ne!(
            turn_transposition_key_with_root(&eor_ab, &eor_root),
            turn_transposition_key_with_root(&eor_ba, &eor_root),
            "announced end-of-round must preserve play_area order"
        );

        // 5. Empty deck (without Long Night or announced end-of-round) preserves play_area order
        // because the player can announce end-of-round and trigger round-reset shuffle.
        let mut empty_deck_root = setup_turn_state(76);
        empty_deck_root.players[0].deck.clear();
        let (ed_ab, _) = play_two(&empty_deck_root, 0, CARD_MARCH, CARD_STAMINA);
        let (ed_ba, _) = play_two(&empty_deck_root, 1, CARD_STAMINA, CARD_MARCH);
        assert_ne!(
            turn_transposition_key_with_root(&ed_ab, &empty_deck_root),
            turn_transposition_key_with_root(&ed_ba, &empty_deck_root),
            "empty deck must preserve play_area order"
        );
    }

    #[test]
    fn used_die_ids_order_preserved_in_turn_mode_for_end_turn_and_source_opening() {
        let mut root = setup_turn_state(83);
        let player_id = root.players[0].id.clone();
        // Configure two distinct basic Source dice held by player 0.
        let die_a = root.source.dice[0].id.clone();
        let die_b = root.source.dice[1].id.clone();
        root.source.dice[0].color = ManaColor::Red;
        root.source.dice[0].taken_by_player_id = Some(player_id.clone());
        root.source.dice[1].color = ManaColor::Blue;
        root.source.dice[1].taken_by_player_id = Some(player_id.clone());
        root.players[0]
            .flags
            .insert(PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN);

        let mut state_ab = root.clone();
        state_ab.players[0].used_die_ids = vec![die_a.clone(), die_b.clone()];
        let mut state_ba = root.clone();
        state_ba.players[0].used_die_ids = vec![die_b.clone(), die_a.clone()];

        // Combat mode keeps existing sorted behavior unchanged.
        assert_eq!(
            combat_transposition_key_with_root(&state_ab, &root),
            combat_transposition_key_with_root(&state_ba, &root),
        );

        // Turn mode MUST distinguish spend order in both root-relative and standalone keys.
        assert_ne!(
            turn_transposition_key_with_root(&state_ab, &root),
            turn_transposition_key_with_root(&state_ba, &root),
            "used_die_ids spend order must produce distinct root-relative Turn keys"
        );
        assert_ne!(
            turn_transposition_key(&state_ab),
            turn_transposition_key(&state_ba),
            "used_die_ids spend order must produce distinct standalone Turn keys"
        );

        // Behavioral proof 1: `return_player_dice` consumes RNG rolls in `used_die_ids` order,
        // producing distinct Source die colors after `EndTurn` on a seed where the two rolls differ.
        let mut found_distinct_source = false;
        for seed in 1..32u32 {
            let mut s_ab = state_ab.clone();
            let mut s_ba = state_ba.clone();
            s_ab.rng = RngState::new(seed);
            s_ba.rng = RngState::new(seed);
            let mut u_ab = UndoStack::new_checkpoint_tracker();
            let mut u_ba = UndoStack::new_checkpoint_tracker();
            let e_ab = s_ab.action_epoch;
            let e_ba = s_ba.action_epoch;
            apply_legal_action(&mut s_ab, &mut u_ab, 0, &LegalAction::EndTurn, e_ab).unwrap();
            apply_legal_action(&mut s_ba, &mut u_ba, 0, &LegalAction::EndTurn, e_ba).unwrap();
            if s_ab.source.dice != s_ba.source.dice {
                found_distinct_source = true;
                break;
            }
        }
        assert!(
            found_distinct_source,
            "EndTurn dice reroll must diverge when used_die_ids order differs"
        );

        // Behavioral proof 2: Source Opening builds choice options in `used_die_ids` spend order.
        let mut so_ab = state_ab.clone();
        let mut so_ba = state_ba.clone();
        let return_entry = ReturnedSourceOpening {
            owner_id: PlayerId::from(TEST_OTHER_PLAYER),
            returning_player_id: player_id,
            used_die_count_at_return: 0,
        };
        so_ab.pending_source_opening_returns.push(return_entry.clone());
        so_ba.pending_source_opening_returns.push(return_entry);
        let mut u_ab = UndoStack::new_checkpoint_tracker();
        let mut u_ba = UndoStack::new_checkpoint_tracker();
        let e_ab = so_ab.action_epoch;
        let e_ba = so_ba.action_epoch;
        apply_legal_action(&mut so_ab, &mut u_ab, 0, &LegalAction::EndTurn, e_ab).unwrap();
        apply_legal_action(&mut so_ba, &mut u_ba, 0, &LegalAction::EndTurn, e_ba).unwrap();
        let (
            Some(ActivePending::SourceOpeningDieChoice { options: opts_ab, .. }),
            Some(ActivePending::SourceOpeningDieChoice { options: opts_ba, .. }),
        ) = (&so_ab.players[0].pending.active, &so_ba.players[0].pending.active)
        else {
            panic!("expected SourceOpeningDieChoice pending after EndTurn");
        };
        assert_ne!(
            opts_ab, opts_ba,
            "Source Opening choice options must follow used_die_ids spend order"
        );
    }

    #[test]
    fn standalone_turn_key_distinguishes_scenario_config() {
        let mut default_cfg = setup_turn_state(97);
        default_cfg.players[0].move_points = 2;

        let has_explore = |s: &GameState| {
            enumerate_legal_actions(s, 0)
                .actions
                .iter()
                .any(|a| matches!(a, LegalAction::Explore { .. }))
        };

        // Pick a revealed frontier hex where `Explore` is legal at 2 Move points
        // (multiplier 1), then verify multiplier 3 makes `Explore` illegal.
        let frontier_coord = default_cfg
            .map
            .hexes
            .values()
            .map(|h| h.coord)
            .find(|&coord| {
                let mut probe = default_cfg.clone();
                probe.players[0].position = Some(coord);
                has_explore(&probe)
            })
            .expect("initial map must have a frontier hex where Explore is legal with 2 Move");
        default_cfg.players[0].position = Some(frontier_coord);

        let mut triple_cfg = default_cfg.clone();
        triple_cfg.scenario_config.explore_cost_multiplier = 3;

        assert!(
            has_explore(&default_cfg),
            "expected Explore to be legal at move_points=2 with explore_cost_multiplier=1"
        );
        assert!(
            !has_explore(&triple_cfg),
            "expected Explore to be illegal at move_points=2 with explore_cost_multiplier=3"
        );
        assert_ne!(
            turn_transposition_key(&default_cfg),
            turn_transposition_key(&triple_cfg),
            "standalone TurnTranspositionKey must distinguish different ScenarioConfig values"
        );
    }

    #[test]
    fn state_key_distinguishes_combat_rewards_stage() {
        let mut prepare = setup_turn_state(98);
        prepare.players[0].end_turn_step = EndTurnStage::PrepareLevelUps;
        let mut combat_rewards = prepare.clone();
        combat_rewards.players[0].end_turn_step = EndTurnStage::CombatRewards;
        let mut level_up = prepare.clone();
        level_up.players[0].end_turn_step = EndTurnStage::LevelUpRewards;

        let k_prepare = turn_transposition_key(&prepare);
        let k_combat_rewards = turn_transposition_key(&combat_rewards);
        let k_level_up = turn_transposition_key(&level_up);
        assert_ne!(k_prepare, k_combat_rewards);
        assert_ne!(k_combat_rewards, k_level_up);
    }
}
