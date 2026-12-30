//! Canonical, equality-checked transposition keys shared by `combat_search` and tree search.
//!
//! Both [`CombatTranspositionKey`] and [`TurnTranspositionKey`] pack canonicalized
//! `GameState` fields into compact `Box<[u8]>` buffers with exact byte equality (`Eq`)
//! rather than lossy hashes. Struct destructuring on `GameState`, `PlayerState`,
//! `CombatState`, and map types is intentionally exhaustive so newly added engine
//! fields fail to compile until explicitly encoded or consciously ignored.

use std::collections::BTreeMap;

use mk_data::cards::{CARD_SPACE_BENDING, CARD_STOUT_RESOLVE, CARD_TOME_OF_ALL_SPELLS};
use mk_data::faction_tokens::VAMPIRIC_CHALICE;
use mk_data::skills::{
    SKILL_ARYTHEA_POLARIZATION, SKILL_BRAEVALAR_REGENERATE, SKILL_KRANG_REGENERATE,
};
use mk_types::effect::CardEffect;
use mk_types::enums::{
    BasicManaColor, CombatContext, CombatPhase, CombatType, Element, EnemyColor, Faction,
    GamePhase, Hero, ManaColor, MazePath, OverlayTileType, PredefinedTileTier, RampagingEnemyType,
    RoundPhase, SiteType, Team, Terrain, TileId, TimeOfDay, UnitState,
};
use mk_types::hex::HexCoord;
use mk_types::ids::PlayerId;
use mk_types::modifier::{
    ActiveModifier, ModifierDuration, ModifierEffect, ModifierScope, ModifierSource, RuleOverride,
};
use mk_types::pending::{PendingQueue, SiteReward};
use mk_types::state::{
    AccumulatedAttack, BannerAttachment, CityState, CombatAccumulator, CombatEnemy,
    CombatEnemyOrigin, CombatState, Crystals, DummyPlayer, ElementalValues, EndTurnStage,
    EnemyTokenPiles, FactionEnemyPiles, FactionLeaderState, FactionTokenPiles, GameDecks,
    GameOffers, GameState, GhostlyAttackPhase, HexEnemy, HexState,
    InteractiveCombatRevealStatus, InteractiveSkillPayload, InteractiveSkillPlacement,
    KeptEnemyToken, LiberationEnemySpawn, LiberationSite, ManaToken, ManaTokenSource, MapState,
    MasterOfChaosState, MysteriousBoxState, MysteriousBoxUsage, OverlayTile, OwnedFactionToken,
    PendingVolkareTurn, PlayerState, PlayerUnit, PrecomputedDummyTurn, PursuingEnemy,
    ReturnedSourceOpening, RuinsToken, RuinsTokenPiles, Site, SkillCooldowns, SkillFlipState,
    SourceDie, TacticState, TileDeck, TilePlacement, TileSlot, VolkareArmyState,
    VolkareCampState, VolkareMovementMode, VolkareQuestState, VolkareState, VolkareTurnStepKind,
    WoundsReceived,
};

// =============================================================================
// Public key types
// =============================================================================

/// Sound, compact, equality-checked transposition key for single-player (`players[0]`) combat DFS.
///
/// Packs canonical combat-relevant state into a single compact `Box<[u8]>` buffer and
/// canonicalizes only field orderings that preserve all legal future actions, scoring,
/// and replay legality. Comparing keys checks exact byte equality (`Eq`) rather than
/// trusting a 64-bit hash alone.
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

/// Sound, compact, equality-checked intra-turn transposition key for tree search (MCTS).
///
/// Unlike [`CombatTranspositionKey`], `TurnTranspositionKey`:
/// - Encodes every overworld field (positions, movement history, map sites/shields/tiles,
///   cities, rounds/phases, tactics, ruins, Volkare, pursuing enemies, and all players).
/// - **Always preserves exact `player.hand` order** so merged DAG nodes keep 100%
///   `LegalActionSet` index alignment (`hand_index`) for cached neural-network logits.
/// - Canonicalizes only order-independent intra-turn fields (`play_area` when no active
///   pending, unrestricted `pure_mana` when no active pending, `active_modifiers` with
///   ephemeral `ModifierId` stripped, and cooldown/used sets) while omitting ephemeral
///   counters (`action_epoch`, `next_instance_counter`, `event_buffer`, `completed_combat`).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct TurnTranspositionKey(Box<[u8]>);

impl TurnTranspositionKey {
    /// Byte length of the packed canonical key (useful for memory diagnostics).
    pub fn encoded_len(&self) -> usize {
        self.0.len()
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum KeyScope {
    Combat,
    Turn,
}

// =============================================================================
// KeyEncoder
// =============================================================================

struct KeyEncoder {
    buf: Vec<u8>,
}

impl KeyEncoder {
    fn new() -> Self {
        Self {
            buf: Vec::with_capacity(256),
        }
    }

    fn finish_combat(self) -> CombatTranspositionKey {
        CombatTranspositionKey(self.buf.into_boxed_slice())
    }

    fn finish_turn(self) -> TurnTranspositionKey {
        TurnTranspositionKey(self.buf.into_boxed_slice())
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

    fn write_json<T: serde::Serialize>(&mut self, val: &T, label: &str) {
        let bytes = serde_json::to_vec(val)
            .unwrap_or_else(|err| panic!("{label} serialization must be infallible: {err}"));
        self.write_bytes(&bytes);
    }

    fn write_option_json<T: serde::Serialize>(&mut self, opt: &Option<T>, label: &str) {
        match opt {
            None => self.write_u8(0),
            Some(val) => {
                self.write_u8(1);
                self.write_json(val, label);
            }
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

    fn write_round_phase(&mut self, p: RoundPhase) {
        self.write_u8(match p {
            RoundPhase::TacticsSelection => 0,
            RoundPhase::TacticRemoval => 1,
            RoundPhase::PlayerTurns => 2,
        });
    }

    fn write_time_of_day(&mut self, t: TimeOfDay) {
        self.write_u8(match t {
            TimeOfDay::Day => 0,
            TimeOfDay::Night => 1,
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

    fn write_site_type(&mut self, s: SiteType) {
        self.write_u8(match s {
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

    fn write_rampaging_enemy_type(&mut self, r: RampagingEnemyType) {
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

    fn write_overlay_tile_type(&mut self, t: OverlayTileType) {
        self.write_u8(match t {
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

    fn write_volkare_movement_mode(&mut self, m: VolkareMovementMode) {
        self.write_u8(match m {
            VolkareMovementMode::Static => 0,
            VolkareMovementMode::Moving => 1,
        });
    }

    fn write_volkare_turn_step_kind(&mut self, k: VolkareTurnStepKind) {
        match k {
            VolkareTurnStepKind::Move { color } => {
                self.write_u8(0);
                self.write_basic_mana_color(color);
            }
            VolkareTurnStepKind::RedAction => self.write_u8(1),
            VolkareTurnStepKind::RedSpell => self.write_u8(2),
        }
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
        }
    }

    fn write_hex_coord(&mut self, h: HexCoord) {
        self.write_i32(h.q);
        self.write_i32(h.r);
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

    /// Encode a mana token for `TurnTranspositionKey`, collapsing non-immediate sources
    /// (`Die` / `Crystal` / `Effect`) into one tag so successor keys stay congruent when
    /// `find_preferred_token_index` consumes an arbitrary equal-rank non-immediate token.
    fn write_turn_mana_token(&mut self, token: &ManaToken) {
        let ManaToken {
            color,
            source,
            cannot_power_spells,
        } = *token;
        self.write_mana_color(color);
        self.write_bool(matches!(source, ManaTokenSource::Immediate));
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

    fn write_ruins_token_piles(&mut self, piles: &RuinsTokenPiles) {
        let RuinsTokenPiles { draw, discard } = piles;
        self.write_slice(draw, |e, id| e.write_str(id.as_str()));
        self.write_slice(discard, |e, id| e.write_str(id.as_str()));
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

    fn write_ruins_token(&mut self, r: &RuinsToken) {
        let RuinsToken {
            token_id,
            is_revealed,
        } = r;
        self.write_str(token_id.as_str());
        self.write_bool(*is_revealed);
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

    fn write_hex_state(&mut self, hex: &HexState) {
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
        self.write_slice(rampaging_enemies, |e, r| e.write_rampaging_enemy_type(*r));
        self.write_slice(enemies, |e, he| e.write_hex_enemy(he));
        self.write_option(ruins_token, |e, r| e.write_ruins_token(r));
        // Chronological order matters for City Leadership tie-breaking.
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
        self.write_option(slot_tier, |e, t| e.write_predefined_tile_tier(*t));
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

    fn write_liberation_enemy_spawn(&mut self, spawn: &LiberationEnemySpawn) {
        let LiberationEnemySpawn {
            color,
            faction,
            count,
            is_revealed,
        } = spawn;
        self.write_enemy_color(*color);
        self.write_option(faction, |e, f| e.write_faction(*f));
        self.write_u8(*count);
        self.write_bool(*is_revealed);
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
        self.write_slice(pending_spawns, |e, s| e.write_liberation_enemy_spawn(s));
        self.write_option(reward, |e, r| e.write_site_reward(r));
        self.write_i8(*reputation_bonus);
        self.write_bool(*shield_on_liberate);
        self.write_bool(*requires_sealing);
        self.write_option(sealed_by, |e, pid| e.write_str(pid.as_str()));
    }

    fn write_map_state(&mut self, map: &MapState) {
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
        self.write_usize(hexes.len());
        for (coord_key, hex) in hexes {
            self.write_str(coord_key);
            self.write_hex_state(hex);
        }
        self.write_slice(tiles, |e, tp| e.write_tile_placement(tp));
        self.write_tile_deck(tile_deck);
        self.write_usize(tile_slots.len());
        for (slot_key, slot) in tile_slots {
            self.write_str(slot_key);
            self.write_tile_slot(slot);
        }
        self.write_usize(walls.len());
        for edge in walls {
            self.write_hex_coord(edge.a);
            self.write_hex_coord(edge.b);
        }
        self.write_usize(overlay_tiles.len());
        for (key, overlay) in overlay_tiles {
            let OverlayTile {
                overlay_type,
                coord,
            } = overlay;
            self.write_str(key);
            self.write_overlay_tile_type(*overlay_type);
            self.write_hex_coord(*coord);
        }
        self.write_usize(liberation_sites.len());
        for (key, ls) in liberation_sites {
            self.write_str(key);
            self.write_liberation_site(ls);
        }
        self.write_usize(maze_path_shields.len());
        for (key, path_map) in maze_path_shields {
            self.write_str(key);
            self.write_usize(path_map.len());
            for (&path, owner) in path_map {
                self.write_maze_path(path);
                self.write_str(owner.as_str());
            }
        }
        self.write_usize(defeated_rampaging_hexes.len());
        for (key, types) in defeated_rampaging_hexes {
            self.write_str(key);
            self.write_slice(types, |e, r| e.write_rampaging_enemy_type(*r));
        }
        self.write_usize(setup_tile_ids.len());
        for &tile_id in setup_tile_ids {
            self.write_tile_id(tile_id);
        }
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
        self.write_slice(garrison, |e, id| e.write_str(id.as_str()));
        self.write_u32(*level);
        self.write_option(secondary_color, |e, c| e.write_basic_mana_color(*c));
        self.write_option(partner_coord, |e, h| e.write_hex_coord(*h));
    }

    fn write_dummy_player(&mut self, dummy: &DummyPlayer) {
        let DummyPlayer {
            hero,
            deck,
            discard,
            crystals,
            precomputed_turns,
            current_turn_index,
        } = dummy;
        self.write_hero(*hero);
        self.write_slice(deck, |e, c| e.write_str(c.as_str()));
        self.write_slice(discard, |e, c| e.write_str(c.as_str()));
        self.write_usize(crystals.len());
        for (&color, &count) in crystals {
            self.write_basic_mana_color(color);
            self.write_u32(count);
        }
        self.write_slice(precomputed_turns, |e, t| {
            let PrecomputedDummyTurn {
                cards_flipped,
                bonus_flipped,
                matched_color,
                deck_remaining_after,
            } = t;
            e.write_u32(*cards_flipped);
            e.write_u32(*bonus_flipped);
            e.write_option(matched_color, |e, c| e.write_basic_mana_color(*c));
            e.write_usize(*deck_remaining_after);
        });
        self.write_usize(*current_turn_index);
    }

    fn write_volkare_state(&mut self, volkare: &VolkareState) {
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
        } = volkare;
        self.write_option(position, |e, h| e.write_hex_coord(*h));
        self.write_volkare_movement_mode(*movement_mode);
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
            e.write_volkare_turn_step_kind(*card_action);
            e.write_u8(*steps_remaining);
            e.write_option(came_from, |e, h| e.write_hex_coord(*h));
            e.write_bool(*ended_on_target_hex);
            e.write_option(return_to_origin_after_combat, |e, h| e.write_hex_coord(*h));
            e.write_bool(*is_phase3_city_defense);
            e.write_option(target_player_idx, |e, idx| e.write_usize(*idx));
        });
    }

    fn write_volkare_camp_state(&mut self, camp: &VolkareCampState) {
        let VolkareCampState {
            coord,
            level,
            is_conquered,
            pursued_hexes,
        } = camp;
        self.write_hex_coord(*coord);
        self.write_u32(*level);
        self.write_bool(*is_conquered);
        self.write_usize(pursued_hexes.len());
        for (hex_key, pid) in pursued_hexes {
            self.write_str(hex_key);
            self.write_str(pid.as_str());
        }
    }

    fn write_volkare_quest_state(&mut self, quest: &VolkareQuestState) {
        let VolkareQuestState {
            portal_coord,
            volkare_won,
        } = quest;
        self.write_hex_coord(*portal_coord);
        self.write_bool(*volkare_won);
    }

    fn write_pursuing_enemy(&mut self, pe: &PursuingEnemy) {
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
        } = pe;
        self.write_u64(*id);
        self.write_str(token_id.as_str());
        self.write_str(enemy_id.as_str());
        self.write_enemy_color(*color);
        self.write_str(target_player_id.as_str());
        self.write_hex_coord(*coord);
        self.write_bool(*is_flipped);
        self.write_option(rampaging_type, |e, r| e.write_rampaging_enemy_type(*r));
        self.write_bool(*from_setup_tile);
    }
}

// =============================================================================
// Exhaustive equality helpers for root-relative delta elision
// =============================================================================

fn opt_eq_with<T>(a: &Option<T>, b: &Option<T>, eq: impl FnOnce(&T, &T) -> bool) -> bool {
    match (a, b) {
        (None, None) => true,
        (Some(x), Some(y)) => eq(x, y),
        _ => false,
    }
}

fn slice_eq_with<T>(a: &[T], b: &[T], mut eq: impl FnMut(&T, &T) -> bool) -> bool {
    a.len() == b.len() && a.iter().zip(b.iter()).all(|(x, y)| eq(x, y))
}

fn btreemap_eq_with<K: Eq, V>(
    a: &BTreeMap<K, V>,
    b: &BTreeMap<K, V>,
    mut eq: impl FnMut(&V, &V) -> bool,
) -> bool {
    a.len() == b.len()
        && a.iter()
            .zip(b.iter())
            .all(|((k1, v1), (k2, v2))| k1 == k2 && eq(v1, v2))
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
        && opt_eq_with(site, &b.site, site_eq)
        && *rampaging_enemies == b.rampaging_enemies
        && *enemies == b.enemies
        && opt_eq_with(ruins_token, &b.ruins_token, ruins_token_eq)
        && *shield_tokens == b.shield_tokens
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

fn tile_deck_eq(a: &TileDeck, b: &TileDeck) -> bool {
    let TileDeck {
        countryside,
        core,
        city_colors,
    } = a;
    *countryside == b.countryside && *core == b.core && *city_colors == b.city_colors
}

fn map_state_eq(a: &MapState, b: &MapState) -> bool {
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
    } = a;
    btreemap_eq_with(hexes, &b.hexes, hex_state_eq)
        && slice_eq_with(tiles, &b.tiles, tile_placement_eq)
        && tile_deck_eq(tile_deck, &b.tile_deck)
        && btreemap_eq_with(tile_slots, &b.tile_slots, tile_slot_eq)
        && *walls == b.walls
        && *overlay_tiles == b.overlay_tiles
        && *liberation_sites == b.liberation_sites
        && *maze_path_shields == b.maze_path_shields
        && *defeated_rampaging_hexes == b.defeated_rampaging_hexes
        && *setup_tile_ids == b.setup_tile_ids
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
        && slice_eq_with(
            precomputed_turns,
            &b.precomputed_turns,
            precomputed_dummy_turn_eq,
        )
        && *current_turn_index == b.current_turn_index
}

fn hex_tokens_match(left: &MapState, right: &MapState) -> bool {
    if left.hexes.len() != right.hexes.len() {
        return false;
    }
    left.hexes.iter().zip(right.hexes.iter()).all(|((k1, h1), (k2, h2))| {
        k1 == k2
            && h1.enemies == h2.enemies
            && opt_eq_with(&h1.ruins_token, &h2.ruins_token, ruins_token_eq)
    })
}

// =============================================================================
// Shared canonical section encoders
// =============================================================================

#[derive(serde::Serialize)]
struct CanonicalModifierPayload<'a> {
    source: &'a ModifierSource,
    duration: ModifierDuration,
    scope: &'a ModifierScope,
    effect: &'a ModifierEffect,
    created_at_round: u32,
    created_by_player_id: &'a PlayerId,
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

    // One-shot/tracking modifiers and sequential element conversions can be
    // order-sensitive when multiple modifiers of the same kind coexist.
    if movement_bonus_count <= 1
        && attack_block_bonus_count <= 1
        && soul_harvester_count <= 1
        && burning_shield_count <= 1
        && dueling_count <= 1
        && attack_conversion_count <= 1
        && hero_damage_reduction_count <= 1
        && faction_token_mod_count <= 1
        && shapeshift_count <= 1
    {
        encoded.sort_unstable();
    }

    enc.write_slice(&encoded, |e, bytes| e.write_bytes(bytes));
}

fn effect_applies_modifier(effect: &CardEffect) -> bool {
    match effect {
        CardEffect::ApplyModifier { .. } => true,
        CardEffect::DiscardCost { then_effect, .. } => effect_applies_modifier(then_effect),
        CardEffect::DiscardForBonus { choice_options, .. } => {
            choice_options.iter().any(effect_applies_modifier)
        }
        CardEffect::DiscardForAttack { attacks_by_color } => attacks_by_color
            .iter()
            .any(|(_, eff)| effect_applies_modifier(eff)),
        CardEffect::Compound { effects } => effects.iter().any(effect_applies_modifier),
        CardEffect::Choice { options } => options.iter().any(effect_applies_modifier),
        CardEffect::Conditional {
            then_effect,
            else_effect,
            ..
        } => {
            effect_applies_modifier(then_effect)
                || else_effect
                    .as_deref()
                    .is_some_and(effect_applies_modifier)
        }
        CardEffect::Scaling { base_effect, .. } => effect_applies_modifier(base_effect),
        _ => false,
    }
}

fn encode_player_state(
    enc: &mut KeyEncoder,
    state: &GameState,
    player_idx: usize,
    player: &PlayerState,
    root_player: Option<&PlayerState>,
    scope: KeyScope,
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

    // `play_area` / `pure_mana` order is only permutation-invariant when no active
    // pending choice exists; pending choices can store hand indices (`DiscardThenContinue`,
    // `BoostTarget`), read `play_area.last()`, or store `token_index` (`PolarizationConvert`).
    // Restricted (`cannot_power_spells`) or immediate-spend tokens also make `pure_mana`
    // order significant because token consumers select matching tokens by priority/order.
    //
    // WHY exact `hand` order in `KeyScope::Turn`: removing two cards from a `Vec` in either
    // order preserves the relative order of remaining cards, so commutative card plays still
    // merge in the intra-turn DAG while guaranteeing 100% `LegalActionSet` `hand_index`
    // alignment with cached NN logits. Sorting `hand` is safe only in combat-DFS (`KeyScope::Combat`)
    // with a root, no active pending, and no `stout_resolve` in hand.
    let has_active_pending = pending_active_opt.is_some();
    let has_restricted_mana = pure_mana
        .iter()
        .any(|token| token.cannot_power_spells || token.is_immediate_spend());
    let preserve_hand_order = match scope {
        KeyScope::Turn => true,
        KeyScope::Combat => {
            root_player.is_none()
                || has_active_pending
                || hand.iter().any(|card| card.as_str() == CARD_STOUT_RESOLVE)
        }
    };
    // WHY: In `KeyScope::Turn`, `play_area.last()` is read by skill-emitted `ApplyModifier`
    // effects (`effect_queue/atomic.rs`), `TimeBendingActive` (or a hand card that can activate
    // it later this turn) returns `play_area` to `hand` in order, and PvP flushes `play_area`
    // into `discard` mid-turn.
    let preserve_play_area_order = has_active_pending
        || (scope == KeyScope::Turn
            && (state.pvp_combat.is_some()
                || crate::card_play::is_rule_active(
                    state,
                    player_idx,
                    RuleOverride::TimeBendingActive,
                )
                || hand.iter().any(|card| {
                    matches!(card.as_str(), CARD_SPACE_BENDING | CARD_TOME_OF_ALL_SPELLS)
                })
                || skills.iter().any(|skill_id| {
                    mk_data::skills::get_skill(skill_id.as_str())
                        .is_some_and(|def| def.effect.as_ref().is_some_and(effect_applies_modifier))
                })));
    // WHY: `Polarization` and `Regenerate` iterate `player.pure_mana` in raw slice order
    // when building `ResolveChoice` options, so swapping token colors flips `choice_index`.
    let preserve_pure_mana_order = has_active_pending
        || has_restricted_mana
        || (scope == KeyScope::Turn
            && skills.iter().any(|skill_id| {
                matches!(
                    skill_id.as_str(),
                    SKILL_ARYTHEA_POLARIZATION
                        | SKILL_KRANG_REGENERATE
                        | SKILL_BRAEVALAR_REGENERATE
                )
            }));

    enc.write_if_changed(root_player.is_some_and(|rp| *id == rp.id), |e| {
        e.write_str(id.as_str());
    });
    if scope == KeyScope::Turn {
        enc.write_if_changed(root_player.is_some_and(|rp| *hero == rp.hero), |e| {
            e.write_hero(*hero);
        });
        enc.write_if_changed(root_player.is_some_and(|rp| *team == rp.team), |e| {
            e.write_option(team, |e, t| e.write_team(*t));
        });
        enc.write_if_changed(
            root_player.is_some_and(|rp| *position == rp.position),
            |e| e.write_option(position, |e, h| e.write_hex_coord(*h)),
        );
        enc.write_if_changed(
            root_player.is_some_and(|rp| *turn_move_history == rp.turn_move_history),
            |e| e.write_slice(turn_move_history, |e, h| e.write_hex_coord(*h)),
        );
        enc.write_if_changed(
            root_player.is_some_and(|rp| *last_move_from == rp.last_move_from),
            |e| e.write_option(last_move_from, |e, h| e.write_hex_coord(*h)),
        );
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
    if preserve_play_area_order {
        enc.write_slice(play_area, |e, c| e.write_str(c.as_str()));
    } else {
        let sorted_play = sorted_clone(play_area);
        enc.write_slice(&sorted_play, |e, c| e.write_str(c.as_str()));
    }

    match scope {
        KeyScope::Combat => {
            if preserve_pure_mana_order {
                enc.write_slice(pure_mana, |e, t| e.write_mana_token(t));
            } else {
                let sorted_mana = sorted_clone(pure_mana);
                enc.write_slice(&sorted_mana, |e, t| e.write_mana_token(t));
            }
        }
        KeyScope::Turn => {
            if preserve_pure_mana_order {
                enc.write_slice(pure_mana, |e, t| e.write_turn_mana_token(t));
            } else {
                let mut sorted_mana: Vec<&ManaToken> = pure_mana.iter().collect();
                sorted_mana.sort_by_key(|t| {
                    (t.color, t.is_immediate_spend(), t.cannot_power_spells)
                });
                enc.write_slice(&sorted_mana, |e, t| e.write_turn_mana_token(t));
            }
        }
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
        |e| e.write_option(bonds_of_loyalty_unit_instance_id, |e, id| e.write_str(id.as_str())),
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

    let SkillFlipState { flipped_skills } = skill_flip_state;
    // WHY: `enumerate_skill_flip_backs` emits `FlipSkillBack` actions in raw `flipped_skills`
    // order, so `KeyScope::Turn` preserves raw order to maintain `LegalActionSet` index alignment.
    match scope {
        KeyScope::Combat => {
            let sorted_flipped = sorted_clone(flipped_skills);
            enc.write_slice(&sorted_flipped, |e, s| e.write_str(s.as_str()));
        }
        KeyScope::Turn => {
            enc.write_slice(flipped_skills, |e, s| e.write_str(s.as_str()));
        }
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
    // Encode canonically sorted `faction_tokens` directly (still 1 byte when empty) so
    // an unsorted `root.faction_tokens` never causes a false miss against a permuted state.
    let mut sorted_tokens: Vec<&OwnedFactionToken> = faction_tokens.iter().collect();
    sorted_tokens.sort_by(|a, b| {
        a.token_id
            .cmp(&b.token_id)
            .then(a.acquired_this_turn.cmp(&b.acquired_this_turn))
    });
    enc.write_slice(&sorted_tokens, |e, t| {
        let OwnedFactionToken {
            token_id,
            acquired_this_turn,
        } = t;
        e.write_str(token_id.as_str());
        e.write_bool(*acquired_this_turn);
    });
    let sorted_used_faction_tokens = sorted_clone(used_faction_tokens_this_turn);
    enc.write_slice(&sorted_used_faction_tokens, |e, id| e.write_str(id.as_str()));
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
                e.write_str(d.die_id.as_str());
                e.write_mana_color(d.color);
            });
            e.write_bool(*mana_steal_used_this_turn);
            e.write_slice(sparing_power_stored, |e, c| e.write_str(c.as_str()));
            e.write_bool(*extra_turn_pending);
            e.write_bool(*mana_search_used_this_turn);
        },
    );

    let sorted_used_dice = sorted_clone(used_die_ids);
    enc.write_slice(&sorted_used_dice, |e, id| e.write_str(id.as_str()));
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
        root_player
            .is_some_and(|rp| *time_bending_set_aside_cards == rp.time_bending_set_aside_cards),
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
    });

    if scheduled_card_effects.is_empty() {
        enc.write_u8(0);
    } else {
        enc.write_u8(1);
        enc.write_json(scheduled_card_effects, "ScheduledCardEffect");
    }

    enc.write_u32(flags.bits());

    enc.write_option_json(pending_active_opt, "ActivePending");
    if pending_deferred_arr.is_empty() {
        enc.write_u8(0);
    } else {
        enc.write_u8(1);
        enc.write_json(pending_deferred_arr, "DeferredPending");
    }
    if pending_continuation.is_empty() {
        enc.write_u8(0);
    } else {
        enc.write_u8(1);
        enc.write_json(pending_continuation, "pending continuation");
    }
    enc.write_option_json(stashed_turn_start_pending, "stashed_turn_start_pending");
    enc.write_option_json(pending_mana_overload, "pending mana overload");

    enc.write_option(maze_entry, |e, entry| {
        e.write_hex_coord(entry.hex_coord);
        e.write_str(entry.site_type.as_str());
        e.write_option(&entry.chosen_unit_instance_id, |e, id| {
            e.write_str(id.as_str());
        });
        e.write_u32(entry.baseline_move_points);
    });
}

fn encode_faction_leaders(
    enc: &mut KeyEncoder,
    faction_leaders: &BTreeMap<Faction, FactionLeaderState>,
    scope: KeyScope,
) {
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
        if scope == KeyScope::Turn {
            enc.write_u8(*initial_level);
            enc.write_option(position, |e, h| e.write_hex_coord(*h));
        }
    }
}

fn encode_combat_state(enc: &mut KeyEncoder, combat: &Option<Box<CombatState>>, scope: KeyScope) {
    enc.write_option(combat, |e, combat_state| {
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
            ranged_siege_defeats,
            city_color,
            secondary_city_color,
            defeat_order: _,
            faction_leader_attacked_in_phase,
            exhausted_leader_ids,
            interactive_combat,
        } = combat_state.as_ref();

        e.write_u8(match phase {
            CombatPhase::RangedSiege => 0,
            CombatPhase::Block => 1,
            CombatPhase::AssignDamage => 2,
            CombatPhase::Attack => 3,
        });
        e.write_slice(enemies, |e, enemy| e.write_enemy(enemy));
        e.write_u32(*wounds_this_combat);
        e.write_bool(*wounds_added_to_hand_this_combat);
        e.write_u32(*fame_gained);
        e.write_bool(*is_at_fortified_site);
        e.write_bool(*is_wall_fortified);
        e.write_usize(wall_fortified_enemy_ids.len());
        for id in wall_fortified_enemy_ids {
            e.write_str(id.as_str());
        }
        e.write_bool(*units_allowed);
        e.write_option(allowed_unit_instance_id, |e, id| e.write_str(id.as_str()));
        e.write_option(maze_path, |e, p| e.write_maze_path(*p));
        e.write_bool(*night_mana_rules);
        e.write_option(assault_origin, |e, h| e.write_hex_coord(*h));
        e.write_option(combat_hex_coord, |e, h| e.write_hex_coord(*h));
        e.write_bool(*all_damage_blocked_this_phase);
        e.write_bool(*discard_enemies_on_failure);
        e.write_u8(match combat_context {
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
        e.write_u32(*fame_multiplier);

        e.write_usize(per_enemy_attack.len());
        for (k, v) in per_enemy_attack {
            e.write_str(k);
            e.write_accumulated_attack(v);
        }
        for map_u32 in [cumbersome_reductions, defend_bonuses, vampiric_armor_bonus] {
            e.write_usize(map_u32.len());
            for (k, v) in map_u32 {
                e.write_str(k);
                e.write_u32(*v);
            }
        }
        for map_per_attack in [cumbersome_attack_reductions, attack_damage_absorbed] {
            e.write_usize(map_per_attack.len());
            for (enemy_id, per_attack) in map_per_attack {
                e.write_str(enemy_id);
                e.write_usize(per_attack.len());
                for (&attack_idx, &amount) in per_attack {
                    e.write_usize(attack_idx);
                    e.write_u32(amount);
                }
            }
        }
        for map_str in [used_defend, damage_redirects] {
            e.write_usize(map_str.len());
            for (k, v) in map_str {
                e.write_str(k);
                e.write_str(v);
            }
        }
        e.write_usize(paid_thugs_damage_influence.len());
        for (k, v) in paid_thugs_damage_influence {
            e.write_str(k);
            e.write_bool(*v);
        }
        e.write_usize(paid_thugs_damage_influence_by_player.len());
        for (player_id, unit_ids) in paid_thugs_damage_influence_by_player {
            e.write_str(player_id.as_str());
            e.write_usize(unit_ids.len());
            for unit_id in unit_ids {
                e.write_str(unit_id.as_str());
            }
        }
        e.write_option(enemy_assignments, |e, assignments| {
            e.write_usize(assignments.len());
            for (k, list) in assignments {
                e.write_str(k);
                e.write_slice(list, |e, s| e.write_str(s));
            }
        });
        if scope == KeyScope::Turn {
            e.write_slice(cooperative_participants, |e, pid| e.write_str(pid.as_str()));
            e.write_option(active_cooperative_participant_idx, |e, idx| {
                e.write_usize(*idx)
            });
        }
        e.write_bool(*paid_heroes_assault_influence);
        // Preserve declared target order: `auto_assign_defend` assigns Defend bonuses
        // greedily in the declared target slice's order.
        e.write_option(declared_attack_targets, |e, targets| {
            e.write_slice(targets, |e, id| e.write_str(id.as_str()));
        });
        e.write_option(declared_attack_type, |e, at| {
            e.write_u8(match at {
                CombatType::Melee => 0,
                CombatType::Ranged => 1,
                CombatType::Siege => 2,
            });
        });
        e.write_bool(*has_paralyze_damage_to_hero);
        e.write_usize(wounds_to_hand_by_player.len());
        for (player_id, count) in wounds_to_hand_by_player {
            e.write_str(player_id.as_str());
            e.write_u32(*count);
        }
        e.write_u32(*ranged_siege_defeats);
        e.write_usize(faction_leader_attacked_in_phase.len());
        for (instance_id, player_id) in faction_leader_attacked_in_phase {
            e.write_str(instance_id.as_str());
            e.write_str(player_id.as_str());
        }
        e.write_usize(exhausted_leader_ids.len());
        for instance_id in exhausted_leader_ids {
            e.write_str(instance_id.as_str());
        }
        let encode_opt_color = |color: Option<BasicManaColor>| match color {
            None => 0u8,
            Some(BasicManaColor::Red) => 1,
            Some(BasicManaColor::Blue) => 2,
            Some(BasicManaColor::Green) => 3,
            Some(BasicManaColor::White) => 4,
        };
        e.write_u8(encode_opt_color(*city_color) + 5 * encode_opt_color(*secondary_city_color));
        // Encode only the chronological player sequence for city-shield-eligible defeats via the
        // canonical `combat::collect_city_shield_owners` helper so transposition keys and city
        // shield attribution share one single source of truth.
        let eligible_defeat_players = crate::combat::collect_city_shield_owners(combat_state);
        e.write_slice(&eligible_defeat_players, |e, pid| e.write_str(pid.as_str()));
        e.write_option(interactive_combat, |e, ic| {
            e.write_str(ic.overseer_id.as_str());
            e.write_str(ic.target_enemy_instance_id.as_str());
            e.write_option(&ic.selected_color, |e, color| e.write_mana_color(*color));
            e.write_u8(match ic.reveal_status {
                InteractiveCombatRevealStatus::AwaitingSelection => 0,
                InteractiveCombatRevealStatus::RuledOutWhite => 1,
                InteractiveCombatRevealStatus::RuledOutRed => 2,
                InteractiveCombatRevealStatus::Revealed => 3,
            });
            e.write_bool(ic.bonus_fame_settled);
        });
    });
}

fn encode_interactive_skill_center(
    enc: &mut KeyEncoder,
    interactive_skill_center: &[InteractiveSkillPlacement],
    scope: KeyScope,
) {
    let write_placement = |e: &mut KeyEncoder, placement: &InteractiveSkillPlacement| {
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
    // WHY: `enumerate_returnable_skills` emits `ReturnInteractiveSkill` in raw center order,
    // so `KeyScope::Turn` preserves raw order to keep `LegalActionSet` indices aligned.
    match scope {
        KeyScope::Combat => {
            let sorted_center = sorted_clone(interactive_skill_center);
            enc.write_slice(&sorted_center, write_placement);
        }
        KeyScope::Turn => {
            enc.write_slice(interactive_skill_center, write_placement);
        }
    }
}

fn encode_source_opening_returns(
    enc: &mut KeyEncoder,
    pending_source_opening_returns: &[ReturnedSourceOpening],
) {
    let sorted_source_opening_returns = sorted_clone(pending_source_opening_returns);
    enc.write_slice(&sorted_source_opening_returns, |e, returned| {
        let ReturnedSourceOpening {
            owner_id,
            returning_player_id,
            used_die_count_at_return,
        } = returned;
        e.write_str(owner_id.as_str());
        e.write_str(returning_player_id.as_str());
        e.write_u32(*used_die_count_at_return);
    });
}

// =============================================================================
// Combat transposition keys
// =============================================================================

pub(crate) fn build_combat_transposition_key(
    state: &GameState,
    root: Option<&GameState>,
) -> CombatTranspositionKey {
    let mut enc = KeyEncoder::new();

    let GameState {
        // Constant single-player-combat metadata (explicitly omitted).
        phase: _,
        darkness_fallen: _,
        portal_closed: _,
        round: _,
        turn_order: _,
        current_player_index: _,
        end_of_round_announced_by,
        players_with_final_turn,
        round_phase: _,
        available_tactics: _,
        removed_tactics: _,
        dummy_player_tactic: _,
        tactics_selection_order: _,
        current_tactic_selector: _,
        city_level: _,
        cities: _,
        scenario_id: _,
        scenario_config: _,
        scenario_end_triggered: _,
        final_turns_remaining: _,
        winning_player_id: _,
        pending_cooperative_assault: _,
        cooperative_assault: _,
        pending_cooperative_assault_end_turn: _,
        faction_leaders,
        pursuing_enemies: _,
        pending_volkare_attack: _,
        last_volkare_attack_outcome: _,
        pending_volkare_coop: _,
        last_volkare_coop_outcome: _,
        final_score_result: _,
        dummy_player,
        volkare: _,
        volkare_camp: _,
        // Monotonic counters/transient buffers (explicitly omitted).
        action_epoch: _,
        next_instance_counter: _,
        event_buffer: _,
        completed_combat: _,
        // Combat-relevant state.
        turn_number,
        time_of_day,
        players,
        map,
        combat,
        pvp_combat: _,
        source,
        offers,
        enemy_tokens,
        ruins_tokens: _,
        faction_tokens: faction_token_piles,
        decks,
        active_modifiers,
        rng,
        wound_pile_count,
        game_ended,
        interactive_skill_center,
        pending_source_opening_returns,
        night_incantation_players: _,
        magical_seals,
        ghostly_attacks: _,
        pending_ghostly_attack,
        pending_action_upgrades: _,
        combat_garrison_fame_gained,
        hero_auction: _,
        volkare_quest: _,
        initial_aa_draft: _,
    } = state;

    enc.write_if_changed(
        root.is_some_and(|r| {
            *end_of_round_announced_by == r.end_of_round_announced_by
                && *players_with_final_turn == r.players_with_final_turn
                && dummy_player.is_some() == r.dummy_player.is_some()
        }),
        |e| {
            e.write_option(end_of_round_announced_by, |e, pid| e.write_str(pid.as_str()));
            e.write_slice(players_with_final_turn, |e, pid| e.write_str(pid.as_str()));
            e.write_bool(dummy_player.is_some());
        },
    );
    enc.write_if_changed(root.is_some_and(|r| *turn_number == r.turn_number), |e| {
        e.write_u32(*turn_number);
    });
    enc.write_if_changed(root.is_some_and(|r| *time_of_day == r.time_of_day), |e| {
        e.write_time_of_day(*time_of_day);
    });
    enc.write_if_changed(
        root.is_some_and(|r| {
            magical_seals == &r.magical_seals
                && *combat_garrison_fame_gained == r.combat_garrison_fame_gained
                && pending_ghostly_attack.as_ref().map(|p| (p.target_player_idx, p.phase))
                    == r.pending_ghostly_attack
                        .as_ref()
                        .map(|p| (p.target_player_idx, p.phase))
        }),
        |e| {
            e.write_slice(magical_seals, |e, seal| {
                e.write_u32(seal.row);
                e.write_u32(seal.threshold);
                e.write_mana_color(seal.color);
            });
            e.write_u32(*combat_garrison_fame_gained);
            e.write_bool(pending_ghostly_attack.is_some());
            if let Some(pending) = pending_ghostly_attack {
                e.write_usize(pending.target_player_idx);
                e.write_u8(match pending.phase {
                    GhostlyAttackPhase::AwaitingResponse => 0,
                    GhostlyAttackPhase::InLimitedCombat => 1,
                    GhostlyAttackPhase::InFullTurn => 2,
                });
            }
        },
    );

    encode_player_state(
        &mut enc,
        state,
        0,
        &players[0],
        root.map(|r| &r.players[0]),
        KeyScope::Combat,
    );
    encode_faction_leaders(&mut enc, faction_leaders, KeyScope::Combat);
    encode_combat_state(&mut enc, combat, KeyScope::Combat);

    enc.write_slice(&source.dice, |e, die| e.write_source_die(die));
    encode_modifiers(&mut enc, active_modifiers);
    enc.write_u32(rng.seed);
    enc.write_u32(rng.counter);
    enc.write_option(wound_pile_count, |e, c| e.write_u32(*c));
    enc.write_bool(*game_ended);

    encode_interactive_skill_center(&mut enc, interactive_skill_center, KeyScope::Combat);
    encode_source_opening_returns(&mut enc, pending_source_opening_returns);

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
    enc.write_if_changed(root.is_some_and(|r| hex_tokens_match(map, &r.map)), |e| {
        e.write_usize(map.hexes.len());
        for (coord_key, hex) in &map.hexes {
            e.write_str(coord_key);
            e.write_slice(&hex.enemies, |e, he| e.write_hex_enemy(he));
            e.write_option(&hex.ruins_token, |e, r| e.write_ruins_token(r));
        }
    });

    enc.finish_combat()
}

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

// =============================================================================
// Full intra-turn transposition keys
// =============================================================================

/// Build a compact, sound intra-turn transposition key relative to a fixed search `root`.
///
/// Preserves exact `player.hand` order (guaranteeing `LegalActionSet` index alignment)
/// and encodes all overworld and combat state while eliding fields equal to `root` to
/// a single tag byte. Ephemeral counters (`action_epoch`, `next_instance_counter`,
/// `event_buffer`, `completed_combat`) are omitted.
///
/// **Important:** Root-relative keys are comparable **only** when generated against
/// the same `root` (matching a fixed determinized search world in `mk-search`).
pub fn turn_transposition_key_with_root(
    state: &GameState,
    root: &GameState,
) -> TurnTranspositionKey {
    let mut enc = KeyEncoder::new();

    let GameState {
        // Ephemeral counters / transient buffers (explicitly omitted).
        action_epoch: _,
        next_instance_counter: _,
        event_buffer: _,
        // Immutable match configuration (constant across every state sharing `root`).
        scenario_config: _,
        // Transient post-combat snapshot: ignored unless a player holds `VAMPIRIC_CHALICE`
        // (`faction_tokens.rs` reads `enemies_defeated` for post-combat legality/wound discard).
        completed_combat,
        // Full turn & overworld state.
        phase,
        time_of_day,
        darkness_fallen,
        portal_closed,
        round,
        turn_order,
        current_player_index,
        end_of_round_announced_by,
        players_with_final_turn,
        players,
        map,
        combat,
        pvp_combat,
        round_phase,
        available_tactics,
        removed_tactics,
        dummy_player_tactic,
        tactics_selection_order,
        current_tactic_selector,
        source,
        offers,
        enemy_tokens,
        ruins_tokens,
        faction_tokens: faction_token_piles,
        decks,
        city_level,
        cities,
        active_modifiers,
        rng,
        wound_pile_count,
        scenario_id,
        scenario_end_triggered,
        final_turns_remaining,
        game_ended,
        winning_player_id,
        pending_volkare_attack,
        last_volkare_attack_outcome,
        pending_volkare_coop,
        last_volkare_coop_outcome,
        pending_cooperative_assault,
        cooperative_assault,
        pending_cooperative_assault_end_turn,
        final_score_result,
        interactive_skill_center,
        pending_source_opening_returns,
        dummy_player,
        volkare,
        volkare_quest,
        volkare_camp,
        faction_leaders,
        pursuing_enemies,
        turn_number,
        night_incantation_players,
        magical_seals,
        ghostly_attacks,
        pending_ghostly_attack,
        pending_action_upgrades,
        combat_garrison_fame_gained,
        initial_aa_draft,
        hero_auction,
    } = state;

    // Top-level round / phase / turn metadata.
    enc.write_if_changed(*phase == root.phase, |e| e.write_game_phase(*phase));
    enc.write_if_changed(*time_of_day == root.time_of_day, |e| {
        e.write_time_of_day(*time_of_day);
    });
    enc.write_bool(*darkness_fallen);
    enc.write_bool(*portal_closed);
    enc.write_if_changed(*round == root.round, |e| e.write_u32(*round));
    enc.write_if_changed(*turn_number == root.turn_number, |e| {
        e.write_u32(*turn_number);
    });
    enc.write_if_changed(*round_phase == root.round_phase, |e| {
        e.write_round_phase(*round_phase);
    });
    enc.write_if_changed(*turn_order == root.turn_order, |e| {
        e.write_slice(turn_order, |e, pid| e.write_str(pid.as_str()));
    });
    enc.write_if_changed(*current_player_index == root.current_player_index, |e| {
        e.write_u32(*current_player_index);
    });
    enc.write_if_changed(
        *end_of_round_announced_by == root.end_of_round_announced_by
            && *players_with_final_turn == root.players_with_final_turn,
        |e| {
            e.write_option(end_of_round_announced_by, |e, pid| e.write_str(pid.as_str()));
            e.write_slice(players_with_final_turn, |e, pid| e.write_str(pid.as_str()));
        },
    );

    // Tactics state (preserve exact order of `available_tactics` for LegalAction parity).
    enc.write_if_changed(
        *available_tactics == root.available_tactics
            && *removed_tactics == root.removed_tactics
            && *dummy_player_tactic == root.dummy_player_tactic
            && *tactics_selection_order == root.tactics_selection_order
            && *current_tactic_selector == root.current_tactic_selector,
        |e| {
            e.write_slice(available_tactics, |e, t| e.write_str(t.as_str()));
            e.write_slice(removed_tactics, |e, t| e.write_str(t.as_str()));
            e.write_option(dummy_player_tactic, |e, t| e.write_str(t.as_str()));
            e.write_slice(tactics_selection_order, |e, pid| e.write_str(pid.as_str()));
            e.write_option(current_tactic_selector, |e, pid| e.write_str(pid.as_str()));
        },
    );

    // Scenario end & outcome fields.
    enc.write_if_changed(*scenario_id == root.scenario_id, |e| {
        e.write_str(scenario_id.as_str());
    });
    enc.write_bool(*scenario_end_triggered);
    enc.write_option(final_turns_remaining, |e, turns| e.write_u32(*turns));
    enc.write_bool(*game_ended);
    enc.write_if_changed(*winning_player_id == root.winning_player_id, |e| {
        e.write_option(winning_player_id, |e, pid| e.write_str(pid.as_str()));
    });

    // All players (exact hand order + full overworld fields).
    enc.write_usize(players.len());
    for (idx, player) in players.iter().enumerate() {
        encode_player_state(&mut enc, state, idx, player, root.players.get(idx), KeyScope::Turn);
    }

    // Combat, PvP, and Faction Leaders.
    encode_faction_leaders(&mut enc, faction_leaders, KeyScope::Turn);
    encode_combat_state(&mut enc, combat, KeyScope::Turn);
    enc.write_option_json(pvp_combat, "PvpCombatState");
    let has_vampiric_chalice = players.iter().any(|p| {
        p.faction_tokens
            .iter()
            .any(|t| t.token_id.as_str() == VAMPIRIC_CHALICE)
    });
    enc.write_option(
        &has_vampiric_chalice
            .then(|| completed_combat.as_ref().map(|cc| cc.enemies_defeated))
            .flatten(),
        |e, defeated| e.write_u32(*defeated),
    );

    // Source, modifiers, RNG, wound pile, interactive skills.
    enc.write_slice(&source.dice, |e, die| e.write_source_die(die));
    encode_modifiers(&mut enc, active_modifiers);
    enc.write_u32(rng.seed);
    enc.write_u32(rng.counter);
    enc.write_option(wound_pile_count, |e, c| e.write_u32(*c));
    encode_interactive_skill_center(&mut enc, interactive_skill_center, KeyScope::Turn);
    encode_source_opening_returns(&mut enc, pending_source_opening_returns);

    // Overworld map, cities, piles, decks, offers (delta-elided against `root`).
    enc.write_if_changed(map_state_eq(map, &root.map), |e| {
        e.write_map_state(map);
    });
    enc.write_if_changed(*city_level == root.city_level, |e| {
        e.write_u32(*city_level);
    });
    enc.write_if_changed(btreemap_eq_with(cities, &root.cities, city_state_eq), |e| {
        e.write_usize(cities.len());
        for (coord_key, city) in cities {
            e.write_str(coord_key);
            e.write_city_state(city);
        }
    });
    enc.write_if_changed(*enemy_tokens == root.enemy_tokens, |e| {
        e.write_enemy_token_piles(enemy_tokens);
    });
    enc.write_if_changed(ruins_token_piles_eq(ruins_tokens, &root.ruins_tokens), |e| {
        e.write_ruins_token_piles(ruins_tokens);
    });
    enc.write_if_changed(*faction_token_piles == root.faction_tokens, |e| {
        e.write_faction_token_piles(faction_token_piles);
    });
    enc.write_if_changed(*decks == root.decks, |e| {
        e.write_game_decks(decks);
    });
    enc.write_if_changed(*offers == root.offers, |e| {
        e.write_game_offers(offers);
    });

    // Solo dummy, Volkare, Shades of Tezla, Druid Nights, competitive variants.
    enc.write_if_changed(
        opt_eq_with(dummy_player, &root.dummy_player, dummy_player_eq),
        |e| e.write_option(dummy_player, |e, d| e.write_dummy_player(d)),
    );
    enc.write_if_changed(*volkare == root.volkare, |e| {
        e.write_option(volkare, |e, v| e.write_volkare_state(v));
    });
    enc.write_if_changed(*volkare_quest == root.volkare_quest, |e| {
        e.write_option(volkare_quest, |e, q| e.write_volkare_quest_state(q));
    });
    enc.write_if_changed(*volkare_camp == root.volkare_camp, |e| {
        e.write_option(volkare_camp, |e, c| e.write_volkare_camp_state(c));
    });
    enc.write_if_changed(*pursuing_enemies == root.pursuing_enemies, |e| {
        e.write_slice(pursuing_enemies, |e, pe| e.write_pursuing_enemy(pe));
    });
    enc.write_if_changed(
        *night_incantation_players == root.night_incantation_players,
        |e| {
            e.write_usize(night_incantation_players.len());
            for pid in night_incantation_players {
                e.write_str(pid.as_str());
            }
        },
    );
    enc.write_if_changed(
        *magical_seals == root.magical_seals
            && *combat_garrison_fame_gained == root.combat_garrison_fame_gained,
        |e| {
            e.write_slice(magical_seals, |e, seal| {
                e.write_u32(seal.row);
                e.write_u32(seal.threshold);
                e.write_mana_color(seal.color);
            });
            e.write_u32(*combat_garrison_fame_gained);
        },
    );

    // Rare optional variant / cooperative / pre-game / end-game structures (1 byte when None).
    enc.write_option_json(pending_volkare_attack, "PendingVolkareAttack");
    enc.write_option_json(last_volkare_attack_outcome, "VolkareAttackOutcome");
    enc.write_option_json(pending_volkare_coop, "PendingVolkareCoopState");
    enc.write_option_json(last_volkare_coop_outcome, "VolkareCoopOutcome");
    enc.write_option_json(pending_cooperative_assault, "CooperativeAssaultProposal");
    enc.write_option_json(cooperative_assault, "CooperativeAssaultState");
    enc.write_option_json(
        pending_cooperative_assault_end_turn,
        "CooperativeAssaultEndTurn",
    );
    enc.write_option_json(final_score_result, "FinalScoreResult");
    enc.write_option_json(ghostly_attacks, "GhostlyAttacksState");
    enc.write_option_json(pending_ghostly_attack, "PendingGhostlyAttack");
    enc.write_option_json(pending_action_upgrades, "ActionUpgradesState");
    enc.write_option_json(initial_aa_draft, "InitialAaDraftState");
    enc.write_option_json(hero_auction, "HeroAuctionState");

    enc.finish_turn()
}

// =============================================================================
// Tests
// =============================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use crate::action_pipeline::apply_legal_action;
    use crate::legal_actions::enumerate_legal_actions;
    use crate::setup::{create_multiplayer_game, create_solo_game, place_initial_tiles};
    use crate::undo::UndoStack;
    use mk_data::cards::{
        CARD_DETERMINATION, CARD_MARCH, CARD_RAGE, CARD_STAMINA, CARD_SWIFTNESS,
    };
    use mk_data::enemies::ENEMY_PROWLERS;
    use mk_data::enemy_piles::format_enemy_token_id;
    use mk_data::scenarios::{first_reconnaissance_2p, SCENARIO_FIRST_RECONNAISSANCE};
    use mk_data::skills::SKILL_ARYTHEA_DARK_PATHS;
    use mk_data::tactics::{TACTIC_EARLY_BIRD, TACTIC_GREAT_START, TACTIC_MANA_STEAL};
    use mk_types::hex::HexEdge;
    use mk_types::ids::{CardId, EnemyId, EnemyTokenId, ModifierId, SkillId, TacticId};
    use mk_types::legal_action::LegalAction;
    use mk_types::modifier::TerrainOrAll;
    use mk_types::pending::{ActivePending, ChoiceResolution};
    use mk_types::state::CompletedCombat;

    fn make_player_turn_root(seed: u32) -> GameState {
        let mut state = create_solo_game(seed, Hero::Arythea);
        place_initial_tiles(&mut state);
        let mut undo = UndoStack::new();
        let epoch = state.action_epoch;
        apply_legal_action(
            &mut state,
            &mut undo,
            0,
            &LegalAction::SelectTactic {
                tactic_id: TacticId::from(TACTIC_EARLY_BIRD),
            },
            epoch,
        )
        .expect("tactic selection must succeed");
        state
    }

    #[test]
    fn turn_key_commutative_card_plays_match_key_and_legal_actions() {
        let mut root = make_player_turn_root(42);
        root.players[0].hand = vec![
            CardId::from(CARD_MARCH),
            CardId::from(CARD_STAMINA),
            CardId::from(CARD_RAGE),
            CardId::from(CARD_SWIFTNESS),
            CardId::from(CARD_DETERMINATION),
        ];

        // Path A: Play March (idx 0) -> Play Stamina (now idx 0).
        let mut path_a = root.clone();
        let mut undo_a = UndoStack::new_checkpoint_tracker();
        let ep = path_a.action_epoch;
        apply_legal_action(
            &mut path_a,
            &mut undo_a,
            0,
            &LegalAction::PlayCardBasic {
                hand_index: 0,
                card_id: CardId::from(CARD_MARCH),
            },
            ep,
        )
        .expect("Play March must succeed");
        let ep = path_a.action_epoch;
        apply_legal_action(
            &mut path_a,
            &mut undo_a,
            0,
            &LegalAction::PlayCardBasic {
                hand_index: 0,
                card_id: CardId::from(CARD_STAMINA),
            },
            ep,
        )
        .expect("Play Stamina must succeed");

        // Path B: Play Stamina (idx 1) -> Play March (still idx 0).
        let mut path_b = root.clone();
        let mut undo_b = UndoStack::new_checkpoint_tracker();
        let ep = path_b.action_epoch;
        apply_legal_action(
            &mut path_b,
            &mut undo_b,
            0,
            &LegalAction::PlayCardBasic {
                hand_index: 1,
                card_id: CardId::from(CARD_STAMINA),
            },
            ep,
        )
        .expect("Play Stamina first must succeed");
        let ep = path_b.action_epoch;
        apply_legal_action(
            &mut path_b,
            &mut undo_b,
            0,
            &LegalAction::PlayCardBasic {
                hand_index: 0,
                card_id: CardId::from(CARD_MARCH),
            },
            ep,
        )
        .expect("Play March second must succeed");

        // Verify the two paths genuinely produced different play_area orders.
        assert_ne!(path_a.players[0].play_area, path_b.players[0].play_area);
        assert_eq!(path_a.players[0].hand, path_b.players[0].hand);

        let key_a = turn_transposition_key_with_root(&path_a, &root);
        let key_b = turn_transposition_key_with_root(&path_b, &root);
        assert_eq!(key_a, key_b);
        assert!(key_a.encoded_len() > 0);

        let actions_a = enumerate_legal_actions(&path_a, 0);
        let actions_b = enumerate_legal_actions(&path_b, 0);
        assert_eq!(
            actions_a.actions, actions_b.actions,
            "merged commutative states must expose identical LegalActionSet in exact index order"
        );
    }

    #[test]
    fn turn_key_canonicalizes_unrestricted_mana_modifiers_cooldowns_and_omits_ephemeral_fields() {
        let root = make_player_turn_root(7);
        let player_id = root.players[0].id.clone();

        let mod_one = |id: &str| ActiveModifier {
            id: ModifierId::from(id),
            source: ModifierSource::Card {
                card_id: CardId::from(CARD_MARCH),
                player_id: player_id.clone(),
            },
            duration: ModifierDuration::Turn,
            scope: ModifierScope::SelfScope,
            effect: ModifierEffect::TerrainCost {
                terrain: TerrainOrAll::Specific(Terrain::Forest),
                amount: -1,
                minimum: 1,
                replace_cost: None,
                coordinate: None,
            },
            created_at_round: 1,
            created_by_player_id: player_id.clone(),
        };
        let mod_two = |id: &str| ActiveModifier {
            id: ModifierId::from(id),
            source: ModifierSource::Card {
                card_id: CardId::from(CARD_STAMINA),
                player_id: player_id.clone(),
            },
            duration: ModifierDuration::Turn,
            scope: ModifierScope::SelfScope,
            effect: ModifierEffect::TerrainCost {
                terrain: TerrainOrAll::Specific(Terrain::Hills),
                amount: -1,
                minimum: 1,
                replace_cost: None,
                coordinate: None,
            },
            created_at_round: 1,
            created_by_player_id: player_id.clone(),
        };

        let mut s1 = root.clone();
        s1.players[0].pure_mana = vec![
            ManaToken {
                color: ManaColor::Red,
                source: ManaTokenSource::Effect,
                cannot_power_spells: false,
            },
            ManaToken {
                color: ManaColor::Blue,
                source: ManaTokenSource::Effect,
                cannot_power_spells: false,
            },
        ];
        s1.active_modifiers = vec![mod_one("mod_1"), mod_two("mod_2")];
        s1.players[0].skill_cooldowns.used_this_turn = vec![
            SkillId::from(SKILL_ARYTHEA_DARK_PATHS),
            SkillId::from(mk_data::skills::SKILL_ARYTHEA_BURNING_POWER),
        ];
        s1.action_epoch = 10;
        s1.next_instance_counter = 100;
        s1.event_buffer.push(mk_types::events::GameEvent::Undone {
            player_id: player_id.clone(),
        });
        s1.completed_combat = Some(CompletedCombat {
            victory: true,
            enemies_defeated: 1,
            fame_gained: 4,
            wounds_taken: 0,
            knocked_out: false,
            volkare_outcome: None,
        });

        let mut s2 = root.clone();
        s2.players[0].pure_mana = vec![
            ManaToken {
                color: ManaColor::Blue,
                source: ManaTokenSource::Effect,
                cannot_power_spells: false,
            },
            ManaToken {
                color: ManaColor::Red,
                source: ManaTokenSource::Effect,
                cannot_power_spells: false,
            },
        ];
        s2.active_modifiers = vec![mod_two("mod_91"), mod_one("mod_92")];
        s2.players[0].skill_cooldowns.used_this_turn = vec![
            SkillId::from(mk_data::skills::SKILL_ARYTHEA_BURNING_POWER),
            SkillId::from(SKILL_ARYTHEA_DARK_PATHS),
        ];
        s2.action_epoch = 999;
        s2.next_instance_counter = 5555;
        s2.event_buffer.clear();
        s2.completed_combat = None;

        assert_eq!(
            turn_transposition_key_with_root(&s1, &root),
            turn_transposition_key_with_root(&s2, &root),
        );
        assert_eq!(
            enumerate_legal_actions(&s1, 0).actions,
            enumerate_legal_actions(&s2, 0).actions,
        );
    }

    #[test]
    fn turn_key_distinguishes_swapped_hand_order() {
        let root = make_player_turn_root(13);

        let mut ab = root.clone();
        ab.players[0].hand = vec![CardId::from(CARD_MARCH), CardId::from(CARD_RAGE)];

        let mut ba = root.clone();
        ba.players[0].hand = vec![CardId::from(CARD_RAGE), CardId::from(CARD_MARCH)];

        assert_ne!(
            turn_transposition_key_with_root(&ab, &root),
            turn_transposition_key_with_root(&ba, &root),
            "swapping player.hand order MUST produce distinct TurnTranspositionKeys"
        );
        assert_ne!(
            enumerate_legal_actions(&ab, 0).actions,
            enumerate_legal_actions(&ba, 0).actions,
            "swapped hands map hand_index=0 to different cards"
        );
    }

    #[test]
    fn turn_key_preserves_restricted_immediate_and_pending_pure_mana_and_play_area() {
        let root = make_player_turn_root(19);

        // 1. Restricted token (`cannot_power_spells`) vs unrestricted token of same color.
        let mut normal = root.clone();
        normal.players[0].pure_mana = vec![ManaToken {
            color: ManaColor::Red,
            source: ManaTokenSource::Effect,
            cannot_power_spells: false,
        }];
        let mut restricted = root.clone();
        restricted.players[0].pure_mana = vec![ManaToken {
            color: ManaColor::Red,
            source: ManaTokenSource::Effect,
            cannot_power_spells: true,
        }];
        assert_ne!(
            turn_transposition_key_with_root(&normal, &root),
            turn_transposition_key_with_root(&restricted, &root),
        );

        // 2. Swapped order when a restricted token is present must stay distinct.
        let mut restricted_ab = root.clone();
        restricted_ab.players[0].pure_mana = vec![
            ManaToken {
                color: ManaColor::Red,
                source: ManaTokenSource::Effect,
                cannot_power_spells: true,
            },
            ManaToken {
                color: ManaColor::Blue,
                source: ManaTokenSource::Effect,
                cannot_power_spells: false,
            },
        ];
        let mut restricted_ba = root.clone();
        restricted_ba.players[0].pure_mana = vec![
            ManaToken {
                color: ManaColor::Blue,
                source: ManaTokenSource::Effect,
                cannot_power_spells: false,
            },
            ManaToken {
                color: ManaColor::Red,
                source: ManaTokenSource::Effect,
                cannot_power_spells: true,
            },
        ];
        assert_ne!(
            turn_transposition_key_with_root(&restricted_ab, &root),
            turn_transposition_key_with_root(&restricted_ba, &root),
        );

        // 3. Immediate-spend token vs Effect token and swapped order with Immediate token.
        let mut imm_ab = root.clone();
        imm_ab.players[0].pure_mana = vec![
            ManaToken {
                color: ManaColor::Red,
                source: ManaTokenSource::Immediate,
                cannot_power_spells: false,
            },
            ManaToken {
                color: ManaColor::Blue,
                source: ManaTokenSource::Effect,
                cannot_power_spells: false,
            },
        ];
        let mut imm_ba = root.clone();
        imm_ba.players[0].pure_mana = vec![
            ManaToken {
                color: ManaColor::Blue,
                source: ManaTokenSource::Effect,
                cannot_power_spells: false,
            },
            ManaToken {
                color: ManaColor::Red,
                source: ManaTokenSource::Immediate,
                cannot_power_spells: false,
            },
        ];
        let mut non_imm = root.clone();
        non_imm.players[0].pure_mana = vec![
            ManaToken {
                color: ManaColor::Red,
                source: ManaTokenSource::Effect,
                cannot_power_spells: false,
            },
            ManaToken {
                color: ManaColor::Blue,
                source: ManaTokenSource::Effect,
                cannot_power_spells: false,
            },
        ];
        assert_ne!(
            turn_transposition_key_with_root(&imm_ab, &root),
            turn_transposition_key_with_root(&non_imm, &root),
        );
        assert_ne!(
            turn_transposition_key_with_root(&imm_ab, &root),
            turn_transposition_key_with_root(&imm_ba, &root),
        );

        // 4. Active pending disables sorting of both `pure_mana` and `play_area`.
        let pending = ActivePending::Choice(mk_types::pending::PendingChoice {
            card_id: Some(CardId::from(CARD_MARCH)),
            skill_id: None,
            unit_instance_id: None,
            options: Vec::new(),
            continuation: Vec::new(),
            movement_bonus_applied: false,
            resolution: ChoiceResolution::Standard,
        });
        let mut pend_ab = root.clone();
        pend_ab.players[0].pending.active = Some(pending.clone());
        pend_ab.players[0].pure_mana = vec![
            ManaToken {
                color: ManaColor::Red,
                source: ManaTokenSource::Effect,
                cannot_power_spells: false,
            },
            ManaToken {
                color: ManaColor::Blue,
                source: ManaTokenSource::Effect,
                cannot_power_spells: false,
            },
        ];
        pend_ab.players[0].play_area = vec![CardId::from(CARD_MARCH), CardId::from(CARD_STAMINA)];

        let mut pend_mana_ba = pend_ab.clone();
        pend_mana_ba.players[0].pure_mana.reverse();
        assert_ne!(
            turn_transposition_key_with_root(&pend_ab, &root),
            turn_transposition_key_with_root(&pend_mana_ba, &root),
        );

        let mut pend_play_ba = pend_ab.clone();
        pend_play_ba.players[0].play_area.reverse();
        assert_ne!(
            turn_transposition_key_with_root(&pend_ab, &root),
            turn_transposition_key_with_root(&pend_play_ba, &root),
        );
    }

    #[test]
    fn turn_key_distinguishes_all_overworld_fields() {
        let root = make_player_turn_root(101);
        let root_key = turn_transposition_key_with_root(&root, &root);
        let p0 = root.players[0].id.clone();
        let p1 = PlayerId::from("player_1");

        // Helper: verify two distinct mutations differ from `root` AND from each other
        // (proving both the root-elision check and the full encoder closure are sound).
        let assert_distinguished = |label: &str, mut_a: &dyn Fn(&mut GameState), mut_b: &dyn Fn(&mut GameState)| {
            let mut sa = root.clone();
            mut_a(&mut sa);
            let mut sb = root.clone();
            mut_b(&mut sb);
            let ka = turn_transposition_key_with_root(&sa, &root);
            let kb = turn_transposition_key_with_root(&sb, &root);
            assert_ne!(ka, root_key, "{label}: variant A must differ from root");
            assert_ne!(kb, root_key, "{label}: variant B must differ from root");
            assert_ne!(ka, kb, "{label}: variant A must differ from variant B");
        };

        assert_distinguished(
            "player.position",
            &|s| s.players[0].position = Some(HexCoord::new(1, 0)),
            &|s| s.players[0].position = Some(HexCoord::new(0, 1)),
        );
        assert_distinguished(
            "player.turn_move_history",
            &|s| s.players[0].turn_move_history = vec![HexCoord::new(0, 0), HexCoord::new(1, 0)],
            &|s| s.players[0].turn_move_history = vec![HexCoord::new(0, 0), HexCoord::new(0, 1)],
        );
        assert_distinguished(
            "player.last_move_from",
            &|s| s.players[0].last_move_from = Some(HexCoord::new(0, 0)),
            &|s| s.players[0].last_move_from = Some(HexCoord::new(1, -1)),
        );
        assert_distinguished(
            "player.pending_incantation_crystal_rolls",
            &|s| s.players[0].pending_incantation_crystal_rolls = 1,
            &|s| s.players[0].pending_incantation_crystal_rolls = 2,
        );

        // Conquered site & shield tokens (including chronological shield order!).
        let first_hex_key = root.map.hexes.keys().next().unwrap().clone();
        assert_distinguished(
            "map.hex.shield_tokens_and_order",
            &|s| {
                let h = s.map.hexes.get_mut(&first_hex_key).unwrap();
                h.shield_tokens = vec![p0.clone(), p1.clone()];
            },
            &|s| {
                let h = s.map.hexes.get_mut(&first_hex_key).unwrap();
                h.shield_tokens = vec![p1.clone(), p0.clone()];
            },
        );
        assert_distinguished(
            "map.hex.site_conquered_and_owner",
            &|s| {
                let h = s.map.hexes.get_mut(&first_hex_key).unwrap();
                h.site = Some(Site {
                    site_type: SiteType::Keep,
                    owner: Some(p0.clone()),
                    is_conquered: true,
                    is_burned: false,
                    is_secret: false,
                    city_color: None,
                    mine_color: None,
                    deep_mine_colors: None,
                });
            },
            &|s| {
                let h = s.map.hexes.get_mut(&first_hex_key).unwrap();
                h.site = Some(Site {
                    site_type: SiteType::Keep,
                    owner: Some(p1.clone()),
                    is_conquered: true,
                    is_burned: false,
                    is_secret: false,
                    city_color: None,
                    mine_color: None,
                    deep_mine_colors: None,
                });
            },
        );
        assert_distinguished(
            "map.tile_deck",
            &|s| {
                s.map.tile_deck.countryside.pop();
            },
            &|s| {
                s.map.tile_deck.countryside.reverse();
            },
        );
        assert_distinguished(
            "map.walls",
            &|s| {
                s.map
                    .walls
                    .insert(HexEdge::new(HexCoord::new(0, 0), HexCoord::new(1, 0)));
            },
            &|s| {
                s.map
                    .walls
                    .insert(HexEdge::new(HexCoord::new(0, 0), HexCoord::new(0, 1)));
            },
        );

        assert_distinguished(
            "cities",
            &|s| {
                s.cities.insert(
                    HexCoord::new(3, -2).key(),
                    CityState {
                        color: BasicManaColor::Red,
                        garrison: vec![EnemyId::from(ENEMY_PROWLERS)],
                        level: 5,
                        secondary_color: None,
                        partner_coord: None,
                    },
                );
            },
            &|s| {
                s.cities.insert(
                    HexCoord::new(3, -2).key(),
                    CityState {
                        color: BasicManaColor::Blue,
                        garrison: vec![EnemyId::from(ENEMY_PROWLERS)],
                        level: 5,
                        secondary_color: None,
                        partner_coord: None,
                    },
                );
            },
        );
        assert_distinguished(
            "scenario_end_and_final_turns",
            &|s| {
                s.scenario_end_triggered = true;
                s.final_turns_remaining = Some(1);
            },
            &|s| {
                s.scenario_end_triggered = true;
                s.final_turns_remaining = Some(2);
            },
        );
        assert_distinguished(
            "phase_round_round_phase",
            &|s| {
                s.round = 2;
            },
            &|s| {
                s.phase = GamePhase::End;
            },
        );
        assert_distinguished(
            "round_phase",
            &|s| s.round_phase = RoundPhase::TacticsSelection,
            &|s| s.round_phase = RoundPhase::TacticRemoval,
        );
        assert_distinguished(
            "available_tactics_order",
            &|s| {
                s.available_tactics = vec![
                    TacticId::from(TACTIC_GREAT_START),
                    TacticId::from(TACTIC_MANA_STEAL),
                ];
            },
            &|s| {
                s.available_tactics = vec![
                    TacticId::from(TACTIC_MANA_STEAL),
                    TacticId::from(TACTIC_GREAT_START),
                ];
            },
        );
        let sample_ruins_token = root
            .ruins_tokens
            .draw
            .first()
            .expect("solo game initializes ruins draw pile")
            .clone();
        let sample_enemy_token = EnemyTokenId::from(format_enemy_token_id(ENEMY_PROWLERS, 1));
        assert_distinguished(
            "map.hex.enemies_and_ruins_reveal",
            &|s| {
                let h = s.map.hexes.get_mut(&first_hex_key).unwrap();
                h.enemies.push(HexEnemy {
                    token_id: sample_enemy_token.clone(),
                    color: EnemyColor::Green,
                    is_revealed: false,
                });
                h.ruins_token = Some(RuinsToken {
                    token_id: sample_ruins_token.clone(),
                    is_revealed: false,
                });
            },
            &|s| {
                let h = s.map.hexes.get_mut(&first_hex_key).unwrap();
                h.enemies.push(HexEnemy {
                    token_id: sample_enemy_token.clone(),
                    color: EnemyColor::Green,
                    is_revealed: true,
                });
                h.ruins_token = Some(RuinsToken {
                    token_id: sample_ruins_token.clone(),
                    is_revealed: true,
                });
            },
        );
        assert_distinguished(
            "ruins_tokens",
            &|s| {
                s.ruins_tokens.draw.pop();
            },
            &|s| {
                s.ruins_tokens.discard.push(sample_ruins_token.clone());
            },
        );
        assert_distinguished(
            "pursuing_enemies",
            &|s| {
                s.pursuing_enemies.push(PursuingEnemy {
                    id: 1,
                    token_id: sample_enemy_token.clone(),
                    enemy_id: EnemyId::from(ENEMY_PROWLERS),
                    color: EnemyColor::Green,
                    target_player_id: p0.clone(),
                    coord: HexCoord::new(1, 0),
                    is_flipped: false,
                    rampaging_type: None,
                    from_setup_tile: false,
                });
            },
            &|s| {
                s.pursuing_enemies.push(PursuingEnemy {
                    id: 1,
                    token_id: sample_enemy_token.clone(),
                    enemy_id: EnemyId::from(ENEMY_PROWLERS),
                    color: EnemyColor::Green,
                    target_player_id: p0.clone(),
                    coord: HexCoord::new(1, 0),
                    is_flipped: true,
                    rampaging_type: None,
                    from_setup_tile: false,
                });
            },
        );
        assert_distinguished(
            "volkare",
            &|s| {
                s.volkare = Some(VolkareState {
                    position: Some(HexCoord::new(2, 0)),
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
            },
            &|s| {
                s.volkare = Some(VolkareState {
                    position: Some(HexCoord::new(3, 0)),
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
            },
        );
        assert_distinguished(
            "volkare_camp",
            &|s| {
                s.volkare_camp = Some(VolkareCampState {
                    coord: HexCoord::new(3, -2),
                    level: 5,
                    is_conquered: false,
                    pursued_hexes: BTreeMap::new(),
                });
            },
            &|s| {
                s.volkare_camp = Some(VolkareCampState {
                    coord: HexCoord::new(3, -2),
                    level: 5,
                    is_conquered: true,
                    pursued_hexes: BTreeMap::new(),
                });
            },
        );
        assert_distinguished(
            "night_incantation_players",
            &|s| {
                s.night_incantation_players.insert(p0.clone());
            },
            &|s| {
                s.night_incantation_players.insert(p1.clone());
            },
        );
        assert_distinguished(
            "dummy_player",
            &|s| {
                if let Some(d) = s.dummy_player.as_mut() {
                    d.current_turn_index += 1;
                }
            },
            &|s| {
                if let Some(d) = s.dummy_player.as_mut() {
                    d.current_turn_index += 2;
                }
            },
        );
        assert_distinguished(
            "faction_leader_position",
            &|s| {
                s.faction_leaders.insert(
                    Faction::Elementalist,
                    FactionLeaderState {
                        faction: Faction::Elementalist,
                        initial_level: 5,
                        current_level: 5,
                        marked_levels: BTreeMap::new(),
                        position: Some(HexCoord::new(1, 0)),
                        defeated: false,
                    },
                );
            },
            &|s| {
                s.faction_leaders.insert(
                    Faction::Elementalist,
                    FactionLeaderState {
                        faction: Faction::Elementalist,
                        initial_level: 5,
                        current_level: 5,
                        marked_levels: BTreeMap::new(),
                        position: Some(HexCoord::new(2, 0)),
                        defeated: false,
                    },
                );
            },
        );

        // Multiplayer non-aliasing: changing players[1] changes the TurnTranspositionKey.
        let mp_root = create_multiplayer_game(
            55,
            &[Hero::Arythea, Hero::Tovak],
            first_reconnaissance_2p(),
            SCENARIO_FIRST_RECONNAISSANCE,
        );
        let mut mp_moved = mp_root.clone();
        mp_moved.players[1].position = Some(HexCoord::new(2, -1));
        assert_ne!(
            turn_transposition_key_with_root(&mp_root, &mp_root),
            turn_transposition_key_with_root(&mp_moved, &mp_root),
        );
    }

    #[test]
    fn turn_key_preserves_play_area_order_under_modifier_skill_and_time_bending() {
        use mk_data::skills::SKILL_KRANG_SPIRIT_GUIDES;

        let root = make_player_turn_root(23);
        let player_id = root.players[0].id.clone();

        // 1. With an ApplyModifier-emitting skill (reads `play_area.last()`), order stays distinct.
        let mut skill_ab = root.clone();
        skill_ab.players[0].skills = vec![SkillId::from(SKILL_KRANG_SPIRIT_GUIDES)];
        skill_ab.players[0].play_area = vec![CardId::from(CARD_MARCH), CardId::from(CARD_STAMINA)];
        let mut skill_ba = skill_ab.clone();
        skill_ba.players[0].play_area.reverse();
        assert_ne!(
            turn_transposition_key_with_root(&skill_ab, &root),
            turn_transposition_key_with_root(&skill_ba, &root),
        );

        // 2. With TimeBendingActive (returns `play_area` to `hand` in order), order stays distinct.
        let mut tb_ab = root.clone();
        tb_ab.active_modifiers.push(ActiveModifier {
            id: ModifierId::from("mod_tb"),
            source: ModifierSource::Card {
                card_id: CardId::from(mk_data::cards::CARD_SPACE_BENDING),
                player_id: player_id.clone(),
            },
            duration: ModifierDuration::Turn,
            scope: ModifierScope::SelfScope,
            effect: ModifierEffect::RuleOverride {
                rule: RuleOverride::TimeBendingActive,
            },
            created_at_round: 1,
            created_by_player_id: player_id,
        });
        tb_ab.players[0].play_area = vec![CardId::from(CARD_MARCH), CardId::from(CARD_STAMINA)];
        let mut tb_ba = tb_ab.clone();
        tb_ba.players[0].play_area.reverse();
        assert_ne!(
            turn_transposition_key_with_root(&tb_ab, &root),
            turn_transposition_key_with_root(&tb_ba, &root),
        );

        // 3. Holding `CARD_SPACE_BENDING` in hand (could activate Time Bending later this turn)
        //    also keeps `play_area` order distinct before activation.
        let mut sb_ab = root.clone();
        sb_ab.players[0].hand = vec![CardId::from(CARD_SPACE_BENDING)];
        sb_ab.players[0].play_area = vec![CardId::from(CARD_MARCH), CardId::from(CARD_STAMINA)];
        let mut sb_ba = sb_ab.clone();
        sb_ba.players[0].play_area.reverse();
        assert_ne!(
            turn_transposition_key_with_root(&sb_ab, &root),
            turn_transposition_key_with_root(&sb_ba, &root),
        );
    }

    #[test]
    fn turn_key_preserves_pure_mana_order_for_polarization_and_canonicalizes_non_immediate_sources()
    {
        let root = make_player_turn_root(29);

        // 1. Polarization / Regenerate iterate `pure_mana` in raw order for choice indices.
        for skill_id in [
            SKILL_ARYTHEA_POLARIZATION,
            SKILL_KRANG_REGENERATE,
            SKILL_BRAEVALAR_REGENERATE,
        ] {
            let mut s_ab = root.clone();
            s_ab.players[0].skills = vec![SkillId::from(skill_id)];
            s_ab.players[0].pure_mana = vec![
                ManaToken {
                    color: ManaColor::Red,
                    source: ManaTokenSource::Effect,
                    cannot_power_spells: false,
                },
                ManaToken {
                    color: ManaColor::Blue,
                    source: ManaTokenSource::Effect,
                    cannot_power_spells: false,
                },
            ];
            let mut s_ba = s_ab.clone();
            s_ba.players[0].pure_mana.reverse();
            assert_ne!(
                turn_transposition_key_with_root(&s_ab, &root),
                turn_transposition_key_with_root(&s_ba, &root),
                "{skill_id}: swapped pure_mana order must stay distinct"
            );
        }

        // 2. Without those skills, non-immediate sources (Crystal vs Effect vs Die) collapse so
        //    removing index 0 preserves successor key congruence.
        let mut ce = root.clone();
        ce.players[0].pure_mana = vec![
            ManaToken {
                color: ManaColor::Red,
                source: ManaTokenSource::Crystal,
                cannot_power_spells: false,
            },
            ManaToken {
                color: ManaColor::Red,
                source: ManaTokenSource::Effect,
                cannot_power_spells: false,
            },
        ];
        let mut ec = root.clone();
        ec.players[0].pure_mana = vec![
            ManaToken {
                color: ManaColor::Red,
                source: ManaTokenSource::Effect,
                cannot_power_spells: false,
            },
            ManaToken {
                color: ManaColor::Red,
                source: ManaTokenSource::Crystal,
                cannot_power_spells: false,
            },
        ];
        assert_eq!(
            turn_transposition_key_with_root(&ce, &root),
            turn_transposition_key_with_root(&ec, &root),
        );
        ce.players[0].pure_mana.remove(0);
        ec.players[0].pure_mana.remove(0);
        assert_eq!(
            turn_transposition_key_with_root(&ce, &root),
            turn_transposition_key_with_root(&ec, &root),
            "remaining Red(Effect) vs Red(Crystal) must stay congruent after consumption"
        );
    }

    #[test]
    fn turn_key_tracks_completed_combat_only_when_vampiric_chalice_held() {
        use mk_types::ids::FactionTokenId;

        let root = make_player_turn_root(31);
        let mk_cc = |enemies_defeated: u32| CompletedCombat {
            victory: true,
            enemies_defeated,
            fame_gained: 4,
            wounds_taken: 0,
            knocked_out: false,
            volkare_outcome: None,
        };

        // Without VAMPIRIC_CHALICE, completed_combat is ignored.
        let mut no_chalice_a = root.clone();
        no_chalice_a.completed_combat = Some(mk_cc(2));
        let mut no_chalice_b = root.clone();
        no_chalice_b.completed_combat = None;
        assert_eq!(
            turn_transposition_key_with_root(&no_chalice_a, &root),
            turn_transposition_key_with_root(&no_chalice_b, &root),
        );

        // With VAMPIRIC_CHALICE, completed_combat.enemies_defeated is tracked.
        let mut with_chalice_none = root.clone();
        with_chalice_none.players[0]
            .faction_tokens
            .push(OwnedFactionToken {
                token_id: FactionTokenId::from(VAMPIRIC_CHALICE),
                acquired_this_turn: false,
            });
        with_chalice_none.completed_combat = None;

        let mut with_chalice_one = with_chalice_none.clone();
        with_chalice_one.completed_combat = Some(mk_cc(1));

        let mut with_chalice_two = with_chalice_none.clone();
        with_chalice_two.completed_combat = Some(mk_cc(2));

        let k_none = turn_transposition_key_with_root(&with_chalice_none, &root);
        let k_one = turn_transposition_key_with_root(&with_chalice_one, &root);
        let k_two = turn_transposition_key_with_root(&with_chalice_two, &root);
        assert_ne!(k_none, k_one);
        assert_ne!(k_one, k_two);
        assert_ne!(k_none, k_two);
    }

    #[test]
    fn turn_key_preserves_flipped_skills_and_interactive_skill_center_order() {
        use mk_data::skills::{
            SKILL_ARYTHEA_RITUAL_OF_PAIN, SKILL_GOLDYX_SOURCE_OPENING,
            SKILL_KRANG_ARCANE_DISGUISE, SKILL_KRANG_SHAMANIC_RITUAL,
        };

        let root = make_player_turn_root(37);
        let p0 = root.players[0].id.clone();

        // 1. Flipped skills preserve raw order (matches `FlipSkillBack` enumeration order).
        let mut flip_ab = root.clone();
        flip_ab.players[0].skill_flip_state.flipped_skills = vec![
            SkillId::from(SKILL_KRANG_SHAMANIC_RITUAL),
            SkillId::from(SKILL_KRANG_ARCANE_DISGUISE),
        ];
        let mut flip_ba = flip_ab.clone();
        flip_ba.players[0].skill_flip_state.flipped_skills.reverse();
        assert_ne!(
            turn_transposition_key_with_root(&flip_ab, &root),
            turn_transposition_key_with_root(&flip_ba, &root),
        );

        // 2. Interactive skill center preserves raw order (matches `ReturnInteractiveSkill` order).
        let mut center_ab = root.clone();
        center_ab.interactive_skill_center = vec![
            InteractiveSkillPlacement {
                skill_id: SkillId::from(SKILL_GOLDYX_SOURCE_OPENING),
                owner_id: p0.clone(),
                placement_turn: 1,
                payload: InteractiveSkillPayload::SourceOpening,
            },
            InteractiveSkillPlacement {
                skill_id: SkillId::from(SKILL_ARYTHEA_RITUAL_OF_PAIN),
                owner_id: p0,
                placement_turn: 1,
                payload: InteractiveSkillPayload::RitualOfPain,
            },
        ];
        let mut center_ba = center_ab.clone();
        center_ba.interactive_skill_center.reverse();
        assert_ne!(
            turn_transposition_key_with_root(&center_ab, &root),
            turn_transposition_key_with_root(&center_ba, &root),
        );
    }

    #[test]
    fn turn_key_merges_permuted_faction_tokens_even_when_root_unsorted() {
        use mk_data::faction_tokens::{FIRE_GEM, ICE_SHARD};
        use mk_types::ids::FactionTokenId;

        let tok_a = OwnedFactionToken {
            token_id: FactionTokenId::from(FIRE_GEM),
            acquired_this_turn: false,
        };
        let tok_b = OwnedFactionToken {
            token_id: FactionTokenId::from(ICE_SHARD),
            acquired_this_turn: false,
        };

        let mut root = make_player_turn_root(41);
        root.players[0].faction_tokens = vec![tok_b.clone(), tok_a.clone()];

        let s_same_as_root = root.clone();
        let mut s_sorted = root.clone();
        s_sorted.players[0].faction_tokens = vec![tok_a, tok_b];

        assert_eq!(
            turn_transposition_key_with_root(&s_same_as_root, &root),
            turn_transposition_key_with_root(&s_sorted, &root),
        );
        assert_eq!(
            enumerate_legal_actions(&s_same_as_root, 0).actions,
            enumerate_legal_actions(&s_sorted, 0).actions,
            "faction-token actions are BTreeSet-sorted and stay index-aligned across token permutations"
        );
    }
}
