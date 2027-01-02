//! Game setup — initial state construction for solo and multiplayer games.
//!
//! Matches the TS `createGameWithPlayers` flow in `GameServer.ts`.

use std::collections::{BTreeMap, BTreeSet};

use arrayvec::ArrayVec;
use mk_data::heroes::{
    build_starting_deck_for_expansions, hero_higher_level_crystals, validate_hero_available,
    validate_heroes_available, HeroSelectionError,
};
use mk_data::enemy_piles::create_enemy_token_piles_with_options;
use mk_data::faction_tokens::create_faction_token_piles;
use mk_data::offers::{create_aa_deck_and_offer, create_spell_deck_and_offer_excluding};
use mk_data::tactics::get_tactics_for_time;
use mk_data::tiles::{find_portal, get_tile_hexes, starting_tile_hexes};
use mk_types::enums::*;
use mk_types::hex::{HexCoord, HexDirection, TILE_PLACEMENT_OFFSETS};
use mk_types::ids::*;
use mk_types::rng::RngState;
use mk_types::scoring::ExpansionId;
use mk_types::state::*;

use crate::dummy_player;

// =============================================================================
// Mana source creation
// =============================================================================

/// Create the ruins token draw pile (shuffled) with empty discard.
pub fn create_ruins_token_piles(rng: &mut RngState) -> RuinsTokenPiles {
    let mut draw = mk_data::ruins_tokens::all_ruins_token_ids();
    rng.shuffle(&mut draw);
    RuinsTokenPiles {
        draw,
        discard: Vec::new(),
    }
}

/// Return the number of Artifacts available in the deck, accounting for lazy initialization.
pub(crate) fn available_artifact_count(decks: &GameDecks) -> usize {
    if !decks.artifact_deck_initialized && decks.artifact_deck.is_empty() {
        mk_data::cards::ARTIFACT_IDS.len()
    } else {
        decks.artifact_deck.len()
    }
}

/// Return `true` when at least one Artifact remains or the deck has not been initialized yet.
pub(crate) fn has_available_artifacts(decks: &GameDecks) -> bool {
    available_artifact_count(decks) > 0
}

/// Lazily populate and shuffle `decks.artifact_deck` once before first Artifact draw or purchase.
///
/// Preserves a preloaded non-empty deck even when `artifact_deck_initialized` is `false` so
/// fixtures and legacy states are marked initialized without overwriting or reshuffling.
pub(crate) fn ensure_artifact_deck_initialized(state: &mut GameState) {
    if !state.decks.artifact_deck_initialized && state.decks.artifact_deck.is_empty() {
        state.decks.artifact_deck = mk_data::cards::ARTIFACT_IDS
            .iter()
            .copied()
            .map(CardId::from)
            .collect();
        state.rng.shuffle(&mut state.decks.artifact_deck);
    }
    state.decks.artifact_deck_initialized = true;
}

/// Create the mana source dice pool with optional all-basic Round 1 reroll rules.
///
/// `dice_count = player_count + 2 + extra_dice`. After initial roll, rerolls any
/// gold/black dice until at least `min_basic` show basic colors (`dice_count` when
/// `require_all_basic` is `true`, otherwise `ceil(dice_count / 2)`).
/// Black dice start depleted during daytime; gold dice start depleted during nighttime.
pub fn create_mana_source(
    player_count: u32,
    extra_dice: u32,
    time_of_day: TimeOfDay,
    require_all_basic: bool,
    rng: &mut RngState,
) -> ManaSource {
    let dice_count = (player_count + 2 + extra_dice) as usize;
    let min_basic = if require_all_basic {
        dice_count
    } else {
        dice_count.div_ceil(2) // ceil(dice_count / 2)
    };

    // Initial roll
    let mut colors: Vec<ManaColor> = (0..dice_count)
        .map(|_| ManaColor::roll(rng))
        .collect();

    // Reroll gold/black until enough basic colors
    loop {
        let basic_count = colors.iter().filter(|c| c.is_basic()).count();
        if basic_count >= min_basic {
            break;
        }
        for color in colors.iter_mut() {
            if !color.is_basic() {
                *color = ManaColor::roll(rng);
            }
        }
    }

    // Build dice with depletion rules
    let dice = colors
        .into_iter()
        .enumerate()
        .map(|(i, color)| {
            let is_depleted = crate::mana::is_depleted_for_time(color, time_of_day);
            SourceDie {
                id: SourceDieId::from(format!("die_{}", i)),
                color,
                is_depleted,
                taken_by_player_id: None,
            }
        })
        .collect();

    ManaSource { dice }
}

// =============================================================================
// Player creation
// =============================================================================

/// Effective starting reputation, overriding scenario defaults under Rampage! variants.
pub fn effective_starting_reputation(config: &ScenarioConfig) -> i8 {
    match config.rampage_variant {
        RampageVariant::None => config.starting_reputation,
        RampageVariant::Rampage => -2,
        RampageVariant::MoreRampage => -4,
    }
}

/// Build a player shell with level/fame/stats initialized and empty hero-specific zones.
fn create_placeholder_player(
    id: &str,
    placeholder_hero: Hero,
    position: HexCoord,
    config: &ScenarioConfig,
    fame_cap: Option<u32>,
) -> PlayerState {
    use mk_data::levels::{get_level_from_fame, get_level_stats, LEVEL_THRESHOLDS, MAX_LEVEL};

    let starting_level = config.starting_level.clamp(1, MAX_LEVEL);
    let raw_fame = config
        .starting_fame
        .max(LEVEL_THRESHOLDS[(starting_level - 1) as usize]);
    let fame = match fame_cap {
        Some(cap) => raw_fame.min(cap),
        None => raw_fame,
    } as i32;
    let level = get_level_from_fame(fame);
    let stats = get_level_stats(level);

    PlayerState {
        id: PlayerId::from(id),
        hero: placeholder_hero,
        team: None,
        position: Some(position),
        turn_move_history: Vec::new(),

        fame,
        relic_pieces: 0,
        level,
        blitz_bonus_level: level,
        reputation: effective_starting_reputation(config),

        armor: stats.armor,
        hand_limit: stats.hand_limit,
        command_tokens: stats.command_slots,

        hand: Vec::new(),
        deck: Vec::new(),
        discard: Vec::new(),
        play_area: Vec::new(),
        removed_cards: Vec::new(),
        drafted_aa_cards: Vec::new(),
        pending_drafted_aa_insert: false,

        units: ArrayVec::new(),
        bonds_of_loyalty_unit_instance_id: None,
        attached_banners: ArrayVec::new(),

        skills: Vec::new(),
        skill_cooldowns: SkillCooldowns::default(),
        skill_flip_state: SkillFlipState::default(),
        remaining_hero_skills: Vec::new(),
        master_of_chaos_state: None,

        kept_enemy_tokens: Vec::new(),
        keepable_enemy_tokens: Vec::new(),
        faction_tokens: Vec::new(),
        used_faction_tokens_this_turn: Vec::new(),

        crystals: Crystals::default(),
        spent_crystals_this_turn: Crystals::default(),

        selected_tactic: None,
        tactic_state: TacticState::default(),

        pure_mana: Vec::new(),
        used_die_ids: Vec::new(),
        mana_draw_die_ids: Vec::new(),
        mana_used_this_turn: Vec::new(),

        combat_accumulator: CombatAccumulator::default(),

        move_points: 0,
        influence_points: 0,
        healing_points: 0,
        enemies_defeated_this_turn: 0,
        cards_played_this_turn: 0,
        wounds_healed_from_hand_this_turn: 0,
        units_healed_this_turn: Vec::new(),
        units_attacked_or_blocked_this_turn: Vec::new(),
        units_recruited_this_interaction: Vec::new(),
        units_recruited_this_turn: Vec::new(),
        spell_colors_cast_this_turn: Vec::new(),
        spells_cast_by_color_this_turn: BTreeMap::new(),
        meditation_hand_limit_bonus: 0,

        wounds_received_this_turn: WoundsReceived::default(),
        time_bending_set_aside_cards: Vec::new(),
        mysterious_box_state: None,
        maze_entry: None,
        last_move_from: None,
        end_turn_step: EndTurnStage::Start,
        scheduled_card_effects: Vec::new(),
        pending_incantation_crystal_rolls: 0,

        flags: PlayerFlags::empty(),
        pending: mk_types::pending::PendingQueue::new(),
    }
}

/// Populate a player's hero, shuffled starting deck, opening hand, skills, and higher-level bonuses.
pub(crate) fn assign_hero_to_player(
    player: &mut PlayerState,
    hero: Hero,
    config: &ScenarioConfig,
    fame_cap: Option<u32>,
    rng: &mut RngState,
) {
    use mk_data::levels::{get_level_from_fame, get_level_stats, LEVEL_THRESHOLDS, MAX_LEVEL};

    let starting_level = config.starting_level.clamp(1, MAX_LEVEL);
    let raw_fame = config
        .starting_fame
        .max(LEVEL_THRESHOLDS[(starting_level - 1) as usize]);
    let fame = match fame_cap {
        Some(cap) => raw_fame.min(cap),
        None => raw_fame,
    } as i32;
    let level = get_level_from_fame(fame);
    let stats = get_level_stats(level);

    let mut deck = build_starting_deck_for_expansions(hero, &config.enabled_expansions);
    rng.shuffle(&mut deck);
    let hand = deck.drain(..stats.hand_limit as usize).collect();

    player.hero = hero;
    player.fame = fame;
    player.level = level;
    player.blitz_bonus_level = level;
    player.armor = stats.armor;
    player.hand_limit = stats.hand_limit;
    player.command_tokens = stats.command_slots;
    player.deck = deck;
    player.hand = hand;
    player.remaining_hero_skills = mk_data::skills::get_hero_skill_ids(hero)
        .iter()
        .map(|&s| SkillId::from(s))
        .collect();
    apply_scenario_skill_removals(player, config);
    if starting_level > 1 && level > 1 {
        for color in hero_higher_level_crystals(hero) {
            crate::mana::gain_crystal(player, color);
        }
        crate::end_turn::queue_level_up_rewards(player, 1, level, rng);
    }
}

/// Create a player with shuffled deck and drawn hand.
fn create_player(
    id: &str,
    hero: Hero,
    position: HexCoord,
    config: &ScenarioConfig,
    fame_cap: Option<u32>,
    rng: &mut RngState,
) -> PlayerState {
    let mut player = create_placeholder_player(id, hero, position, config, fame_cap);
    assign_hero_to_player(&mut player, hero, config, fame_cap, rng);
    player
}

// =============================================================================
// Map setup
// =============================================================================

/// Place the starting tile on the map at origin (0,0).
pub(crate) fn place_starting_tile(tile_id: TileId) -> MapState {
    let center = HexCoord::new(0, 0);
    let hexes_def = starting_tile_hexes(tile_id).expect("Unknown starting tile");

    let mut hexes = BTreeMap::new();
    for tile_hex in hexes_def {
        // Starting tile center is at origin, so world coord = local coord
        let coord = crate::movement::rotated_world_coord(center, tile_hex.local, 0);
        let site = tile_hex.site_type.map(|st| Site {
            site_type: st,
            owner: None,
            is_conquered: false,
            is_burned: false,
            is_secret: false,
            city_color: None,
            mine_color: None,
            deep_mine_colors: None,
        });
        hexes.insert(
            coord.key(),
            HexState {
                coord,
                terrain: tile_hex.terrain,
                tile_id,
                site,
                rampaging_enemies: ArrayVec::new(),
                enemies: ArrayVec::new(),
                ruins_token: None,
                shield_tokens: Vec::new(),
            },
        );
    }

    let tiles = vec![TilePlacement {
        tile_id,
        center_coord: center,
        revealed: true,
        rotation: 0,
        revealed_by: None,
    }];

    MapState {
        hexes,
        tiles,
        tile_deck: TileDeck::default(),
        tile_slots: BTreeMap::new(),
        walls: BTreeSet::new(),
        overlay_tiles: BTreeMap::new(),
        liberation_sites: BTreeMap::new(),
        maze_path_shields: BTreeMap::new(),
        defeated_rampaging_hexes: BTreeMap::new(),
        setup_tile_ids: BTreeSet::new(),
    }
}

// =============================================================================
// Full game setup
// =============================================================================

/// Create a solo game (1 player) with the given seed and hero.
///
/// Uses the First Reconnaissance scenario:
/// - Starting Tile A placed at origin
/// - 3 mana source dice (1 player + 2)
/// - 6 day tactics available
/// - Round 1, daytime, tactics selection phase
/// - Tile deck created from scenario config (8 countryside + 2 core + 1 city)
///
/// Note: Does NOT place initial countryside tiles. Call `place_initial_tiles()`
/// after this to place the scenario's starting map tiles (e.g., NE + E for Wedge).
pub fn create_solo_game(seed: u32, hero: Hero) -> GameState {
    create_solo_game_with_scenario(
        seed,
        hero,
        mk_data::scenarios::first_reconnaissance(),
        mk_data::scenarios::SCENARIO_FIRST_RECONNAISSANCE,
    )
}

/// Whether Shades of Tezla faction tokens are active for `config`.
pub fn are_faction_tokens_enabled(config: &ScenarioConfig) -> bool {
    config.enabled_expansions.contains(&ExpansionId::ShadesOfTezla) && !config.just_fame_variant
}

/// Whether the Shades of Tezla "Just Fame" variant (no faction tokens, +1 Fame on
/// non-summoned faction enemy defeat) is active for `config`.
pub fn is_just_fame_active(config: &ScenarioConfig) -> bool {
    config.enabled_expansions.contains(&ExpansionId::ShadesOfTezla) && config.just_fame_variant
}

fn init_faction_tokens(config: &ScenarioConfig, rng: &mut RngState) -> FactionTokenPiles {
    if are_faction_tokens_enabled(config) {
        create_faction_token_piles(rng)
    } else {
        FactionTokenPiles::default()
    }
}

/// Spell IDs the scenario removes from the Spell deck before shuffling.
pub(crate) fn scenario_excluded_spells(config: &ScenarioConfig) -> &'static [&'static str] {
    if config.remove_competitive_spells {
        &mk_data::offers::COMPETITIVE_SPELL_IDS
    } else {
        &[]
    }
}

/// Apply scenario-driven Skill deck removals to a freshly created player.
fn apply_scenario_skill_removals(player: &mut PlayerState, config: &ScenarioConfig) {
    if config.remove_interactive_skills {
        player
            .remaining_hero_skills
            .retain(|skill| !mk_data::skills::is_interactive_skill(skill.as_str()));
    }
}

/// Apply Friendly Game variant overrides onto `config`, preserving any stricter
/// flags already set by the scenario preset.
pub fn apply_friendly_variants(config: &mut ScenarioConfig, variants: FriendlyGameVariants) {
    if variants.no_interactive_spells {
        config.remove_competitive_spells = true;
    }
    if variants.no_interactive_skills {
        config.remove_interactive_skills = true;
    }
    if variants.no_pvp_combat {
        config.pvp_enabled = false;
    }
    if variants.friendly_mana {
        config.friendly_mana = true;
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum SetupError {
    Hero(HeroSelectionError),
    Liberation(crate::liberation::LiberationSetupError),
    InvalidFactionLeaderLevel { faction: Faction, level: u8 },
    InvalidTeamAssignment(String),
    InvalidAuctionSetup(String),
}

impl std::fmt::Display for SetupError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Hero(err) => err.fmt(f),
            Self::Liberation(err) => write!(f, "Invalid liberation rule {err:?}"),
            Self::InvalidFactionLeaderLevel { faction, level } =>
                write!(f, "Invalid {faction:?} leader level {level}"),
            Self::InvalidTeamAssignment(reason) => write!(f, "Invalid team assignment: {reason}"),
            Self::InvalidAuctionSetup(reason) => write!(f, "Invalid auction setup: {reason}"),
        }
    }
}

impl std::error::Error for SetupError {}

fn create_faction_leaders_for_scenario(
    config: &ScenarioConfig,
) -> Result<BTreeMap<Faction, FactionLeaderState>, SetupError> {
    use mk_data::faction_leaders::{get_faction_leader_level_stats, leader_id_for_faction};

    let mut leaders = BTreeMap::new();
    for (&faction, &level) in &config.initial_faction_leader_levels {
        if get_faction_leader_level_stats(leader_id_for_faction(faction), level).is_none() {
            return Err(SetupError::InvalidFactionLeaderLevel { faction, level });
        }
        leaders.insert(faction, FactionLeaderState {
            faction,
            initial_level: level,
            current_level: level,
            marked_levels: BTreeMap::new(),
            position: None,
            defeated: false,
        });
    }
    Ok(leaders)
}

/// Create a solo game (1 player + Dummy player) for an arbitrary solo scenario,
/// validating that the chosen hero is unlocked by `scenario_config.enabled_expansions`.
pub fn try_create_solo_game_with_scenario(
    seed: u32,
    hero: Hero,
    scenario_config: ScenarioConfig,
    scenario_id: &str,
) -> Result<GameState, SetupError> {
    validate_hero_available(hero, &scenario_config.enabled_expansions).map_err(SetupError::Hero)?;
    build_solo_game(seed, hero, scenario_config, scenario_id)
}

/// Create a solo game (1 player + Dummy player) for an arbitrary solo scenario.
///
/// Note: Does NOT place initial countryside tiles. Call `place_initial_tiles()`
/// after this to place the scenario's starting map tiles.
pub fn create_solo_game_with_scenario(
    seed: u32,
    hero: Hero,
    scenario_config: ScenarioConfig,
    scenario_id: &str,
) -> GameState {
    build_solo_game(seed, hero, scenario_config, scenario_id).expect("valid solo scenario")
}

fn build_solo_game(
    seed: u32,
    hero: Hero,
    scenario_config: ScenarioConfig,
    scenario_id: &str,
) -> Result<GameState, SetupError> {
    crate::liberation::validate_rules(&scenario_config.liberation_rules).map_err(SetupError::Liberation)?;
    let faction_leaders = create_faction_leaders_for_scenario(&scenario_config)?;
    let mut rng = RngState::new(seed);

    // Place starting tile (explicit override, else StartingA for Wedge, StartingB for Open*/Predefined)
    let starting_tile_id = starting_tile_for_config(&scenario_config);
    let mut map = place_starting_tile(starting_tile_id);
    if scenario_config.ambush_non_setup_rampaging {
        map.setup_tile_ids.insert(starting_tile_id);
    }

    // Create tile deck from scenario config
    map.tile_deck = mk_data::tiles::create_tile_deck(&scenario_config, &mut rng);

    // Generate tile slots for map shape constraints (+1 for starting CoreVolkare in Volkare's Return/Quest)
    let total_tiles = 1
        + map.tile_deck.countryside.len() as u32
        + map.tile_deck.core.len() as u32
        + u32::from(scenario_config.volkare_return.is_some() || scenario_config.volkare_quest.is_some());
    map.tile_slots = generate_tile_slots_for_config(&scenario_config, total_tiles);

    // Find portal hex for player start position
    let hexes_def_for_portal = starting_tile_hexes(starting_tile_id).unwrap();
    let portal_local = find_portal(hexes_def_for_portal).expect("Starting tile must have portal");
    let player_pos = HexCoord::new(portal_local.q, portal_local.r);

    // Initialize magical seals before creating players so starting fame respects the cap.
    let magical_seals = crate::fame::init_magical_seals(scenario_config.variants.magical_seals, &mut rng);
    let initial_fame_cap = crate::fame::fame_cap_for_seals(&magical_seals);

    // Create player
    let player_id = "player_0";
    let mut player = create_player(
        player_id,
        hero,
        player_pos,
        &scenario_config,
        initial_fame_cap,
        &mut rng,
    );
    if !scenario_config.draft_at_start {
        crate::end_turn::promote_level_up_reward(&mut player);
    }

    let initial_time = scenario_config.day_night_sequence.time_of_day_for_round(1);
    let require_all_basic = scenario_config
        .day_night_sequence
        .rerolls_initial_special_mana();

    // Create mana source (deferred until initial AA draft finishes when draft_at_start is true)
    let source = if scenario_config.draft_at_start {
        ManaSource { dice: Vec::new() }
    } else {
        create_mana_source(
            1,
            scenario_config.extra_source_dice,
            initial_time,
            require_all_basic,
            &mut rng,
        )
    };

    // Create enemy token piles
    let enemy_tokens =
        create_enemy_token_piles_with_options(&mut rng, scenario_config.sort_enemies_by_faction);
    let ghostly_attacks: Option<GhostlyAttacksState> = None;

    // Create offers and decks (deferred until initial AA draft finishes when draft_at_start is true)
    let (aa_deck, aa_offer, spell_deck, spell_offer, unit_deck, elite_unit_deck, unit_offer) =
        if scenario_config.draft_at_start {
            (
                Vec::new(),
                Vec::new(),
                Vec::new(),
                Vec::new(),
                Vec::new(),
                Vec::new(),
                Vec::new(),
            )
        } else {
            let (aa_deck, aa_offer) = create_aa_deck_and_offer(&mut rng);
            let (spell_deck, spell_offer) = create_spell_deck_and_offer_excluding(
                &mut rng,
                scenario_excluded_spells(&scenario_config),
            );
            let (unit_deck, elite_unit_deck, unit_offer) =
                mk_data::unit_offers::create_unit_deck_and_offer_with_options(
                    &mut rng,
                    1,
                    (&scenario_config).into(),
                );
            (
                aa_deck,
                aa_offer,
                spell_deck,
                spell_offer,
                unit_deck,
                elite_unit_deck,
                unit_offer,
            )
        };

    // Create dummy player for solo mode (skipped when dummy_tactic_order is None, e.g. Volkare's Return/Quest)
    let dummy_player = if scenario_config.dummy_tactic_order == DummyTacticOrder::None
        || scenario_config.volkare_return.is_some()
        || scenario_config.volkare_quest.is_some()
    {
        None
    } else {
        let dummy_hero = dummy_player::select_dummy_hero_for_expansions(
            &[hero],
            &scenario_config.enabled_expansions,
            &mut rng,
        );
        Some(dummy_player::create_dummy_player_for_expansions(
            dummy_hero,
            &scenario_config.enabled_expansions,
            &mut rng,
        ))
    };

    // Initial tactics matching Round 1 time of day
    let available_tactics: Vec<TacticId> = get_tactics_for_time(initial_time)
        .iter()
        .map(|&s| TacticId::from(s))
        .collect();

    let player_id_owned = PlayerId::from(player_id);
    let mut turn_order = vec![player_id_owned.clone()];
    if dummy_player.is_some() {
        turn_order.push(PlayerId::from(dummy_player::DUMMY_PLAYER_ID));
    }

    let ruins_tokens = create_ruins_token_piles(&mut rng);
    let faction_tokens = init_faction_tokens(&scenario_config, &mut rng);

    let mut state = GameState {
        faction_leaders,
        phase: GamePhase::Round,
        time_of_day: initial_time,
        darkness_fallen: false,
        portal_closed: false,
        round: 1,
        turn_order,
        current_player_index: 0,
        end_of_round_announced_by: None,
        players_with_final_turn: Vec::new(),
        players: vec![player],
        map,
        combat: None,

        round_phase: RoundPhase::TacticsSelection,
        available_tactics,
        removed_tactics: Vec::new(),
        dummy_player_tactic: None,
        tactics_selection_order: vec![player_id_owned.clone()],
        current_tactic_selector: Some(player_id_owned),

        source,
        offers: GameOffers {
            advanced_actions: aa_offer,
            spells: spell_offer,
            units: unit_offer,
            ..GameOffers::default()
        },
        enemy_tokens,
        ruins_tokens,
        faction_tokens,
        decks: GameDecks {
            advanced_action_deck: aa_deck,
            spell_deck,
            unit_deck,
            elite_unit_deck,
            ..GameDecks::default()
        },

        city_level: scenario_config.default_city_level,
        cities: BTreeMap::new(),

        active_modifiers: Vec::new(),
        action_epoch: 0,
        next_instance_counter: 1,

        rng,

        wound_pile_count: None, // unlimited

        scenario_id: ScenarioId::from(scenario_id),
        scenario_config,
        scenario_end_triggered: false,
        final_turns_remaining: None,
        game_ended: false,
        winning_player_id: None,

        pending_cooperative_assault: None,
        cooperative_assault: None,
        pending_cooperative_assault_end_turn: None,
        pursuing_enemies: Vec::new(),
        pending_volkare_attack: None,
        last_volkare_attack_outcome: None,
        pending_volkare_coop: None,
        last_volkare_coop_outcome: None,
        final_score_result: None,

        interactive_skill_center: Vec::new(),
        pending_source_opening_returns: Vec::new(),

        dummy_player,
        volkare: None,
        volkare_camp: None,
        volkare_quest: None,

        turn_number: 0,
        night_incantation_players: BTreeSet::new(),
        magical_seals,
        ghostly_attacks,
        pending_ghostly_attack: None,
        pending_action_upgrades: None,
        combat_garrison_fame_gained: 0,
        initial_aa_draft: None,
        hero_auction: None,

        event_buffer: Vec::new(),

        completed_combat: None,
        pvp_combat: None,
    };
    init_volkare_return_setup(&mut state);
    init_volkare_quest_setup(&mut state);
    if state.scenario_config.draft_at_start {
        crate::draft_at_start::init_initial_aa_draft(&mut state);
    }
    Ok(state)
}

/// Shared Volkare's Return (#506) / Blitz (#507) setup for both solo and multiplayer games.
pub(crate) fn init_volkare_return_setup(state: &mut GameState) {
    let Some(vr) = state.scenario_config.volkare_return.clone() else {
        return;
    };
    init_volkare_entity(state, HexCoord::new(1, -3), vr.volkare_level, vr.volkare_deck_wounds);
}

/// Shared Volkare's Quest (#508) setup for both solo and multiplayer games.
pub(crate) fn init_volkare_quest_setup(state: &mut GameState) {
    let Some(vq) = state.scenario_config.volkare_quest.clone() else {
        return;
    };
    state.volkare_quest = Some(VolkareQuestState {
        portal_coord: HexCoord::new(0, 0),
        volkare_won: false,
    });
    init_volkare_entity(
        state,
        VOLKARE_QUEST_CAMP_COORD,
        vq.volkare_level,
        vq.volkare_deck_wounds,
    );
}

/// Shared Volkare entity/army/deed-deck initialization used by Return (#506), Blitz (#507), and Quest (#508).
fn init_volkare_entity(
    state: &mut GameState,
    camp_coord: HexCoord,
    volkare_level: u32,
    wound_count: u32,
) {
    let used_heroes: Vec<Hero> = state.players.iter().map(|p| p.hero).collect();
    let expansions = state.scenario_config.enabled_expansions.clone();
    let volkare_hero =
        mk_data::heroes::select_unused_hero(&used_heroes, &expansions, &mut state.rng);
    crate::volkare::spawn_volkare(state, Some(camp_coord), VolkareMovementMode::Moving);
    let deck_cfg =
        crate::volkare::VolkareDeckConfig::standard(volkare_hero, wound_count, expansions);
    crate::volkare::init_volkare_deed_deck(state, &deck_cfg);
    let army = crate::volkare_army::create_volkare_army(
        volkare_level,
        false,
        &mut state.enemy_tokens,
        &mut state.rng,
    );
    let extra_hero_skills = if state.players.len() == 1 {
        mk_data::skills::get_hero_skill_ids(volkare_hero)
            .iter()
            .copied()
            .filter(|id| !mk_data::skills::is_interactive_skill(id))
            .map(SkillId::from)
            .collect()
    } else {
        Vec::new()
    };
    if let Some(ref mut volkare) = state.volkare {
        volkare.army = Some(army);
        volkare.extra_hero_skills = extra_hero_skills;
    }
    crate::volkare::refresh_indecisive_unit_marks(state);
}

/// Create a multiplayer game (2-5 players), validating heroes and optional 2v2 teams.
pub fn try_create_multiplayer_game_with_teams(
    seed: u32,
    heroes: &[Hero],
    teams: Option<&[Team]>,
    scenario_config: ScenarioConfig,
    scenario_id: &str,
) -> Result<GameState, SetupError> {
    validate_heroes_available(heroes, &scenario_config.enabled_expansions).map_err(SetupError::Hero)?;
    build_multiplayer_game(seed, heroes, teams, scenario_config, scenario_id)
}

/// Create a multiplayer game (2-5 players), validating that all chosen heroes
/// are unlocked by `scenario_config.enabled_expansions`.
pub fn try_create_multiplayer_game(
    seed: u32,
    heroes: &[Hero],
    scenario_config: ScenarioConfig,
    scenario_id: &str,
) -> Result<GameState, SetupError> {
    try_create_multiplayer_game_with_teams(seed, heroes, None, scenario_config, scenario_id)
}

/// Create a multiplayer game (2-5 players) with the given seed, heroes, and scenario.
///
/// Key differences from solo:
/// - `player_count = heroes.len()` (2-5)
/// - Creates N PlayerState entries, all at the portal position
/// - Mana dice = `player_count + 2`
/// - No dummy player
/// - Turn order: all human player IDs
/// - Tactic selection order: all players (reversed — last picks first)
pub fn create_multiplayer_game(
    seed: u32,
    heroes: &[Hero],
    scenario_config: ScenarioConfig,
    scenario_id: &str,
) -> GameState {
    build_multiplayer_game(seed, heroes, None, scenario_config, scenario_id)
        .expect("valid multiplayer scenario")
}

/// Create a multiplayer game starting in `GamePhase::Setup` for Auctioning the Heroes (#475).
pub fn try_create_multiplayer_auction_game_with_teams(
    seed: u32,
    player_count: usize,
    teams: Option<&[Team]>,
    mut scenario_config: ScenarioConfig,
    scenario_id: &str,
) -> Result<GameState, SetupError> {
    if !(2..=MAX_PLAYERS).contains(&player_count) {
        return Err(SetupError::InvalidAuctionSetup(format!(
            "Auctioning the Heroes requires 2-{MAX_PLAYERS} players, got {player_count}."
        )));
    }
    let available = mk_data::heroes::available_heroes(&scenario_config.enabled_expansions);
    if available.len() < player_count {
        return Err(SetupError::InvalidAuctionSetup(format!(
            "Auctioning the Heroes for {player_count} players requires at least {player_count} available heroes, got {}.",
            available.len()
        )));
    }
    scenario_config.auction_heroes = true;
    build_multiplayer_game_inner(seed, player_count, None, teams, scenario_config, scenario_id)
}

/// Create a multiplayer auction game (2-5 players) without team assignments.
pub fn try_create_multiplayer_auction_game(
    seed: u32,
    player_count: usize,
    scenario_config: ScenarioConfig,
    scenario_id: &str,
) -> Result<GameState, SetupError> {
    try_create_multiplayer_auction_game_with_teams(seed, player_count, None, scenario_config, scenario_id)
}

/// Convenience wrapper creating a multiplayer auction game for tests.
pub fn create_multiplayer_auction_game(
    seed: u32,
    player_count: usize,
    scenario_config: ScenarioConfig,
    scenario_id: &str,
) -> GameState {
    try_create_multiplayer_auction_game(seed, player_count, scenario_config, scenario_id)
        .expect("valid multiplayer auction scenario")
}

fn resolve_team_assignments(
    player_count: usize,
    teams_enabled: bool,
    teams: Option<&[Team]>,
) -> Result<Option<[Team; 4]>, SetupError> {
    if teams_enabled {
        if player_count != 4 {
            return Err(SetupError::InvalidTeamAssignment(format!(
                "Team scenarios require exactly 4 players, got {player_count}."
            )));
        }
        let resolved = match teams {
            Some(assigned) => {
                if !crate::teams::is_balanced_2v2(assigned) {
                    return Err(SetupError::InvalidTeamAssignment(
                        "Team scenarios require 2 TeamA and 2 TeamB players.".to_string(),
                    ));
                }
                [assigned[0], assigned[1], assigned[2], assigned[3]]
            }
            None => crate::teams::DEFAULT_2V2_TEAMS,
        };
        Ok(Some(resolved))
    } else if teams.is_some() {
        Err(SetupError::InvalidTeamAssignment(
            "Team assignments are not allowed when teams_enabled is false.".to_string(),
        ))
    } else {
        Ok(None)
    }
}

fn build_multiplayer_game(
    seed: u32,
    heroes: &[Hero],
    teams: Option<&[Team]>,
    scenario_config: ScenarioConfig,
    scenario_id: &str,
) -> Result<GameState, SetupError> {
    let player_count = heroes.len();
    assert!(
        (2..=MAX_PLAYERS).contains(&player_count),
        "Multiplayer requires 2-{MAX_PLAYERS} players, got {player_count}"
    );
    build_multiplayer_game_inner(
        seed,
        player_count,
        Some(heroes),
        teams,
        scenario_config,
        scenario_id,
    )
}

fn build_multiplayer_game_inner(
    seed: u32,
    player_count: usize,
    heroes: Option<&[Hero]>,
    teams: Option<&[Team]>,
    mut scenario_config: ScenarioConfig,
    scenario_id: &str,
) -> Result<GameState, SetupError> {
    crate::liberation::validate_rules(&scenario_config.liberation_rules).map_err(SetupError::Liberation)?;
    let faction_leaders = create_faction_leaders_for_scenario(&scenario_config)?;
    let resolved_teams = resolve_team_assignments(player_count, scenario_config.teams_enabled, teams)?;
    let is_auction = heroes.is_none();

    scenario_config.tactic_removal_mode =
        mk_data::scenarios::effective_tactic_removal_mode(player_count, &scenario_config);

    let mut rng = RngState::new(seed);

    // Place starting tile (explicit override, else StartingA for Wedge, StartingB for Open*/Predefined)
    let starting_tile_id = starting_tile_for_config(&scenario_config);
    let mut map = place_starting_tile(starting_tile_id);
    if scenario_config.ambush_non_setup_rampaging {
        map.setup_tile_ids.insert(starting_tile_id);
    }

    // Create tile deck from scenario config
    map.tile_deck = mk_data::tiles::create_tile_deck(&scenario_config, &mut rng);

    // Generate tile slots for map shape constraints (+1 for starting CoreVolkare in Volkare's Return/Quest)
    let total_tiles = 1
        + map.tile_deck.countryside.len() as u32
        + map.tile_deck.core.len() as u32
        + u32::from(scenario_config.volkare_return.is_some() || scenario_config.volkare_quest.is_some());
    map.tile_slots = generate_tile_slots_for_config(&scenario_config, total_tiles);

    // Find portal hex for player start position
    let hexes_def_for_portal = starting_tile_hexes(starting_tile_id).unwrap();
    let portal_local = find_portal(hexes_def_for_portal).expect("Starting tile must have portal");
    let player_pos = HexCoord::new(portal_local.q, portal_local.r);

    // Initialize magical seals before creating players so starting fame respects the cap.
    let magical_seals = crate::fame::init_magical_seals(scenario_config.variants.magical_seals, &mut rng);
    let initial_fame_cap = crate::fame::fame_cap_for_seals(&magical_seals);

    // Create players (placeholders with empty decks/hands when Auctioning the Heroes is active)
    let available_auction_heroes = is_auction
        .then(|| mk_data::heroes::available_heroes(&scenario_config.enabled_expansions));
    let mut players = Vec::with_capacity(player_count);
    let mut player_ids = Vec::with_capacity(player_count);
    for i in 0..player_count {
        let pid = format!("player_{}", i);
        let mut player = match heroes {
            Some(selected) => create_player(
                &pid,
                selected[i],
                player_pos,
                &scenario_config,
                initial_fame_cap,
                &mut rng,
            ),
            None => {
                let placeholder = available_auction_heroes
                    .as_ref()
                    .expect("present when is_auction")[i];
                create_placeholder_player(&pid, placeholder, player_pos, &scenario_config, initial_fame_cap)
            }
        };
        if let Some(team_arr) = resolved_teams {
            player.team = Some(team_arr[i]);
        }
        player_ids.push(PlayerId::from(pid.as_str()));
        players.push(player);
    }
    if !is_auction && !scenario_config.draft_at_start {
        crate::end_turn::promote_level_up_reward(&mut players[0]);
    }

    let initial_time = scenario_config.day_night_sequence.time_of_day_for_round(1);
    let require_all_basic = scenario_config
        .day_night_sequence
        .rerolls_initial_special_mana();

    // Create mana source (deferred until initial AA draft finishes when draft_at_start is true)
    let source = if scenario_config.draft_at_start {
        ManaSource { dice: Vec::new() }
    } else {
        create_mana_source(
            player_count as u32,
            scenario_config.extra_source_dice,
            initial_time,
            require_all_basic,
            &mut rng,
        )
    };

    // Create enemy token piles
    let mut enemy_tokens =
        create_enemy_token_piles_with_options(&mut rng, scenario_config.sort_enemies_by_faction);

    // Initialize Lost Legion Ghostly Attacks face-down tokens on the Fame track (#505).
    let ghostly_attacks = crate::ghostly_attacks::init_ghostly_attacks(
        scenario_config.variants.ghostly_attacks,
        player_count,
        &mut enemy_tokens,
        &mut rng,
    );

    // Create offers and decks (deferred until initial AA draft finishes when draft_at_start is true)
    let (aa_deck, aa_offer, spell_deck, spell_offer, unit_deck, elite_unit_deck, unit_offer) =
        if scenario_config.draft_at_start {
            (
                Vec::new(),
                Vec::new(),
                Vec::new(),
                Vec::new(),
                Vec::new(),
                Vec::new(),
                Vec::new(),
            )
        } else {
            let (aa_deck, aa_offer) = create_aa_deck_and_offer(&mut rng);
            let (spell_deck, spell_offer) = create_spell_deck_and_offer_excluding(
                &mut rng,
                scenario_excluded_spells(&scenario_config),
            );
            let (unit_deck, elite_unit_deck, unit_offer) =
                mk_data::unit_offers::create_unit_deck_and_offer_with_options(
                    &mut rng,
                    player_count,
                    (&scenario_config).into(),
                );
            (
                aa_deck,
                aa_offer,
                spell_deck,
                spell_offer,
                unit_deck,
                elite_unit_deck,
                unit_offer,
            )
        };

    // Initial tactics matching Round 1 time of day
    let mut available_tactics: Vec<TacticId> = get_tactics_for_time(initial_time)
        .iter()
        .map(|&s| TacticId::from(s))
        .collect();

    // Cooperative multiplayer scenarios with a dummy tactic order include a Dummy player
    // when an unused hero is available. In auction mode, spawn after all human heroes win.
    let dummy_player = if let Some(selected_heroes) = heroes {
        let has_unused_dummy_hero =
            mk_data::heroes::available_heroes(&scenario_config.enabled_expansions)
                .iter()
                .any(|h| !selected_heroes.contains(h));
        let should_spawn_dummy = mk_data::scenarios::is_cooperative_scenario(&scenario_config)
            && scenario_config.dummy_tactic_order != DummyTacticOrder::None
            && has_unused_dummy_hero;
        if should_spawn_dummy {
            let dummy_hero = dummy_player::select_dummy_hero_for_expansions(
                selected_heroes,
                &scenario_config.enabled_expansions,
                &mut rng,
            );
            Some(dummy_player::create_dummy_player_for_expansions(
                dummy_hero,
                &scenario_config.enabled_expansions,
                &mut rng,
            ))
        } else {
            None
        }
    } else {
        None
    };

    // Turn order: all human players (plus Dummy when active)
    let mut turn_order = player_ids.clone();
    if dummy_player.is_some() {
        turn_order.push(PlayerId::from(dummy_player::DUMMY_PLAYER_ID));
    }

    // If Dummy picks before humans, assign its Round 1 tactic immediately.
    let dummy_player_tactic = if dummy_player.is_some()
        && scenario_config.dummy_tactic_order == DummyTacticOrder::BeforeHumans
    {
        rng.random_index(available_tactics.len())
            .map(|idx| available_tactics.remove(idx))
    } else {
        None
    };

    let (phase, tactics_selection_order, current_tactic_selector, hero_auction) =
        if let Some(available_heroes) = available_auction_heroes {
            let mut selection_order = player_ids.clone();
            rng.shuffle(&mut selection_order);
            let picker_id = selection_order[0].clone();
            let auction = HeroAuctionState {
                selection_order,
                available_heroes,
                assigned_heroes: BTreeMap::new(),
                bids_paid: BTreeMap::new(),
                sub_phase: HeroAuctionSubPhase::Picking,
                picker_id,
                nominated_hero: None,
                highest_bidder: None,
                highest_bid: 0,
                folded: Vec::new(),
                awaiting_response: Vec::new(),
                place_initial_tiles_on_finish: false,
            };
            (GamePhase::Setup, Vec::new(), None, Some(auction))
        } else {
            let order: Vec<PlayerId> = player_ids.iter().rev().cloned().collect();
            let first = order.first().cloned();
            (GamePhase::Round, order, first, None)
        };

    let ruins_tokens = create_ruins_token_piles(&mut rng);
    let faction_tokens = init_faction_tokens(&scenario_config, &mut rng);

    let mut state = GameState {
        faction_leaders,
        phase,
        time_of_day: initial_time,
        darkness_fallen: false,
        portal_closed: false,
        round: 1,
        turn_order,
        current_player_index: 0,
        end_of_round_announced_by: None,
        players_with_final_turn: Vec::new(),
        players,
        map,
        combat: None,

        round_phase: RoundPhase::TacticsSelection,
        available_tactics,
        removed_tactics: Vec::new(),
        dummy_player_tactic,
        tactics_selection_order,
        current_tactic_selector,

        source,
        offers: GameOffers {
            advanced_actions: aa_offer,
            spells: spell_offer,
            units: unit_offer,
            ..GameOffers::default()
        },
        enemy_tokens,
        ruins_tokens,
        faction_tokens,
        decks: GameDecks {
            advanced_action_deck: aa_deck,
            spell_deck,
            unit_deck,
            elite_unit_deck,
            ..GameDecks::default()
        },

        city_level: scenario_config.default_city_level,
        cities: BTreeMap::new(),

        active_modifiers: Vec::new(),
        action_epoch: 0,
        next_instance_counter: 1,

        rng,

        wound_pile_count: None,

        scenario_id: ScenarioId::from(scenario_id),
        scenario_config,
        scenario_end_triggered: false,
        final_turns_remaining: None,
        game_ended: false,
        winning_player_id: None,

        pending_cooperative_assault: None,
        cooperative_assault: None,
        pending_cooperative_assault_end_turn: None,
        pursuing_enemies: Vec::new(),
        pending_volkare_attack: None,
        last_volkare_attack_outcome: None,
        pending_volkare_coop: None,
        last_volkare_coop_outcome: None,
        final_score_result: None,

        interactive_skill_center: Vec::new(),
        pending_source_opening_returns: Vec::new(),

        dummy_player,
        volkare: None,
        volkare_camp: None,
        volkare_quest: None,

        turn_number: 0,
        night_incantation_players: BTreeSet::new(),
        magical_seals,
        ghostly_attacks,
        pending_ghostly_attack: None,
        pending_action_upgrades: None,
        combat_garrison_fame_gained: 0,
        initial_aa_draft: None,
        hero_auction,

        event_buffer: Vec::new(),

        completed_combat: None,
        pvp_combat: None,
    };
    if !is_auction {
        init_volkare_return_setup(&mut state);
        init_volkare_quest_setup(&mut state);
        if state.scenario_config.draft_at_start {
            crate::draft_at_start::init_initial_aa_draft(&mut state);
        }
    }
    Ok(state)
}

/// Create a two-player game using the 2-player First Reconnaissance scenario.
///
/// Convenience wrapper around `create_multiplayer_game()` for tests.
pub fn create_two_player_game(seed: u32, hero1: Hero, hero2: Hero) -> GameState {
    let scenario_config = mk_data::scenarios::first_reconnaissance_2p();
    create_multiplayer_game(
        seed,
        &[hero1, hero2],
        scenario_config,
        mk_data::scenarios::SCENARIO_FIRST_RECONNAISSANCE_2P,
    )
}

/// Place initial countryside tiles adjacent to the starting tile.
///
/// For the First Reconnaissance scenario (Wedge shape), this places 2 tiles
/// at NE and E from origin. Should be called after `create_solo_game()` for
/// games that need the full starting map (e.g., the UI server).
pub fn place_initial_tiles(state: &mut GameState) {
    if let Some(ref mut draft) = state.initial_aa_draft {
        draft.place_initial_tiles_on_finish = true;
        return;
    }
    if state.scenario_config.draft_at_start {
        if let Some(ref mut auction) = state.hero_auction {
            auction.place_initial_tiles_on_finish = true;
            return;
        }
    }
    let random_orientation = state.scenario_config.random_tile_orientation;
    let mut placements: Vec<(TileId, HexCoord, u8)> = Vec::new();
    if state.scenario_config.map_shape == MapShape::Predefined {
        let reveal_all = state.scenario_config.reveal_all_tiles_at_setup;
        let is_volkare_quest = state.scenario_config.volkare_quest.is_some();
        let layout = state.scenario_config.predefined_layout.clone();
        for spec in layout {
            if !spec.revealed_at_setup && !reveal_all {
                continue;
            }
            let tile_id = if is_volkare_quest && spec.coord == VOLKARE_QUEST_CAMP_COORD {
                // Volkare's Quest places CoreVolkare at (15, -10) without consuming a Core tile.
                TileId::CoreVolkare
            } else {
                let deck = match spec.tier {
                    PredefinedTileTier::Countryside => &mut state.map.tile_deck.countryside,
                    PredefinedTileTier::Core => &mut state.map.tile_deck.core,
                };
                if deck.is_empty() {
                    continue;
                }
                deck.remove(0)
            };
            let rotation = if random_orientation {
                crate::movement::roll_tile_rotation(&mut state.rng)
            } else {
                0
            };
            if let Some(tile_hexes) = get_tile_hexes(tile_id) {
                let city_color =
                    crate::movement::resolve_revealed_city_color(state, tile_id, tile_hexes);
                crate::movement::place_tile_on_map_with_city_color(
                    &mut state.map,
                    tile_id,
                    spec.coord,
                    tile_hexes,
                    rotation,
                    city_color,
                );
                crate::movement::register_revealed_cities_with_color(
                    state,
                    spec.coord,
                    tile_hexes,
                    rotation,
                    city_color,
                );
            }
            state.map.tiles.push(TilePlacement {
                tile_id,
                center_coord: spec.coord,
                revealed: true,
                rotation,
                revealed_by: None,
            });
            if let Some(slot) = state.map.tile_slots.get_mut(&spec.coord.key()) {
                slot.filled = true;
            }
            placements.push((tile_id, spec.coord, rotation));
        }
    } else {
        let initial_directions = initial_tile_directions(state.scenario_config.map_shape);
        let starting_center = HexCoord::new(0, 0);

        let is_volkare_return = state.scenario_config.volkare_return.is_some();
        for &dir in initial_directions {
            // In Volkare's Return, the leftmost initial slot (NE) holds Volkare's Camp
            // without consuming a Countryside tile from the stack.
            let tile_id = if is_volkare_return && dir == HexDirection::NE {
                TileId::CoreVolkare
            } else if !state.map.tile_deck.countryside.is_empty() {
                state.map.tile_deck.countryside.remove(0)
            } else {
                continue;
            };

            let rotation = if random_orientation {
                crate::movement::roll_tile_rotation(&mut state.rng)
            } else {
                0
            };

            // Calculate placement position
            let offset = TILE_PLACEMENT_OFFSETS
                .iter()
                .find(|(d, _)| *d == dir)
                .map(|(_, off)| *off)
                .expect("Invalid direction");
            let new_center = HexCoord::new(starting_center.q + offset.q, starting_center.r + offset.r);

            // Place tile hexes on map
            if let Some(tile_hexes) = get_tile_hexes(tile_id) {
                let city_color =
                    crate::movement::resolve_revealed_city_color(state, tile_id, tile_hexes);
                crate::movement::place_tile_on_map_with_city_color(
                    &mut state.map,
                    tile_id,
                    new_center,
                    tile_hexes,
                    rotation,
                    city_color,
                );
                crate::movement::register_revealed_cities_with_color(
                    state,
                    new_center,
                    tile_hexes,
                    rotation,
                    city_color,
                );
            }

            // Track tile placement
            state.map.tiles.push(TilePlacement {
                tile_id,
                center_coord: new_center,
                revealed: true,
                rotation,
                revealed_by: None,
            });

            // Mark tile slot as filled
            if let Some(slot) = state.map.tile_slots.get_mut(&new_center.key()) {
                slot.filled = true;
            }

            placements.push((tile_id, new_center, rotation));
        }
    }

    // Draw enemies, ruins tokens, and monastery AAs onto initial tiles
    // (and collect any secret-site triggers for Dungeon Lords).
    let mut secret_site_triggers = Vec::new();
    for (tile_id, center, rotation) in placements {
        if state.scenario_config.ambush_non_setup_rampaging {
            state.map.setup_tile_ids.insert(tile_id);
        }
        if let Some(tile_hexes) = get_tile_hexes(tile_id) {
            crate::movement::draw_enemies_on_tile(
                state,
                tile_id,
                center,
                tile_hexes,
                rotation,
                None,
            );
            crate::faction_scenarios::apply_faction_tile_reveal_rules(
                state,
                tile_id,
                center,
                tile_hexes,
                rotation,
            );
            crate::movement::draw_ruins_tokens_on_tile(state, center, tile_hexes, rotation);
            crate::movement::draw_monastery_aas_on_tile(state, tile_hexes);
            if state.scenario_config.secret_dungeons_enabled {
                secret_site_triggers.extend(
                    crate::dungeon_lords::collect_secret_site_triggers_for_tile(
                        center,
                        tile_hexes,
                        rotation,
                    ),
                );
            }
        }
    }

    apply_scenario_initial_overlays(state);
    if !state.scenario_config.liberation_rules.is_empty() {
        let coords: Vec<_> = state.map.hexes.values().map(|hex| hex.coord).collect();
        crate::liberation::apply_liberation_rules_on_coords(state, &coords);
    }
    if !secret_site_triggers.is_empty() {
        // Defer player 0's initial LevelUpReward until setup secret-site placement finishes
        // so Dungeon Lords + Higher-Level Start never clobbers the skill pick.
        if let Some(player) = state.players.first_mut() {
            if let Some(mk_types::pending::ActivePending::LevelUpReward(reward)) = matches!(
                player.pending.active,
                Some(mk_types::pending::ActivePending::LevelUpReward(_))
            )
            .then(|| player.pending.active.take())
            .flatten()
            {
                if let Some(mk_types::pending::DeferredPending::LevelUpRewards(rewards)) =
                    player.pending.deferred.iter_mut().find(|d| {
                        matches!(d, mk_types::pending::DeferredPending::LevelUpRewards(_))
                    })
                {
                    rewards.insert(0, reward);
                } else {
                    player.pending.deferred.push(
                        mk_types::pending::DeferredPending::LevelUpRewards(vec![reward]),
                    );
                }
            }
        }
        crate::dungeon_lords::enqueue_secret_site_triggers(state, secret_site_triggers, 0, true);
    }
}

/// Apply scenario-configured initial location overlay tiles onto revealed map hexes.
pub fn apply_scenario_initial_overlays(state: &mut GameState) {
    let placements = state.scenario_config.initial_overlays.clone();
    for placement in placements {
        crate::movement::place_overlay_tile(state, placement.overlay_type, placement.coord)
            .expect("valid scenario initial overlay placement");
    }
}

/// Return the `(NE, E)` basis offsets for the hex tile flower lattice.
pub(crate) fn tile_lattice_basis() -> (HexCoord, HexCoord) {
    let ne_offset = TILE_PLACEMENT_OFFSETS
        .iter()
        .find(|(d, _)| *d == HexDirection::NE)
        .map(|(_, off)| *off)
        .unwrap();
    let e_offset = TILE_PLACEMENT_OFFSETS
        .iter()
        .find(|(d, _)| *d == HexDirection::E)
        .map(|(_, off)| *off)
        .unwrap();
    (ne_offset, e_offset)
}

/// Generate tile slots for a Wedge map shape.
///
/// The Wedge is a triangular grid expanding NE and E from origin.
/// Row 0 = origin (1 slot). Row N = N+1 slots, computed by all
/// combinations of NE and E steps that total N from origin.
///
/// `total_tiles` is the total number of map tiles (including starting tile),
/// determining how many rows to generate.
fn generate_wedge_slots(total_tiles: u32) -> BTreeMap<String, TileSlot> {
    let (ne_offset, e_offset) = tile_lattice_basis();

    let mut slots = BTreeMap::new();

    // Row 0 = starting tile at origin (already placed, mark filled)
    let origin = HexCoord::new(0, 0);
    slots.insert(
        origin.key(),
        TileSlot {
            coord: origin,
            row: 0,
            column: 0,
            filled: true,
            slot_tier: None,
        },
    );

    // Compute how many rows we need. Each row N has N+1 slots.
    // Total slots through row R = sum(1..=R+1) = (R+1)(R+2)/2.
    // We need enough rows to fit `total_tiles` slots.
    let mut max_row = 0u32;
    let mut cumulative = 1u32; // row 0 has 1 slot
    while cumulative < total_tiles {
        max_row += 1;
        cumulative += max_row + 1;
    }

    // Add 2 extra rows so core/city tiles always have interior (non-coastline)
    // slots available, even if the player fills all interior slots in earlier
    // rows with countryside tiles first. The wedge has no row limit per rules.
    max_row += 2;

    // Generate rows 1..max_row. For each row, column 0 is the NE-most
    // position and column N is the E-most.
    for row in 1..=max_row {
        for col in 0..=row {
            // coord = origin + NE_offset * (row - col) + E_offset * col
            let ne_steps = (row - col) as i32;
            let e_steps = col as i32;
            let coord = HexCoord::new(
                ne_offset.q * ne_steps + e_offset.q * e_steps,
                ne_offset.r * ne_steps + e_offset.r * e_steps,
            );
            slots.insert(
                coord.key(),
                TileSlot {
                    coord,
                    row,
                    column: col as i32,
                    filled: false,
                    slot_tier: None,
                },
            );
        }
    }

    slots
}

/// Starting tile ID for a scenario config (uses explicit override if set).
pub(crate) fn starting_tile_for_config(config: &ScenarioConfig) -> TileId {
    config
        .starting_tile
        .unwrap_or_else(|| starting_tile_for_shape(config.map_shape))
}

/// Starting tile ID for a given map shape (Rulebook: Wedge uses Side A, Open/Predefined use Side B).
pub(crate) fn starting_tile_for_shape(shape: MapShape) -> TileId {
    match shape {
        MapShape::Wedge => TileId::StartingA,
        MapShape::Open
        | MapShape::Open3
        | MapShape::Open4
        | MapShape::Open5
        | MapShape::Predefined => TileId::StartingB,
    }
}

/// Inclusive `(min_col, max_col)` column bounds for Open map shapes on the
/// `(NE, E)` flower lattice (`col = -i`, where `NE` is col `-1`, `E` is col `0`,
/// `SE` is col `+1`). Returns `None` for `MapShape::Wedge` and `MapShape::Predefined`.
pub(crate) fn open_map_col_bounds(shape: MapShape) -> Option<(i32, i32)> {
    match shape {
        MapShape::Wedge | MapShape::Predefined => None,
        MapShape::Open3 => Some((-1, 1)),
        MapShape::Open4 => Some((-1, 2)),
        MapShape::Open5 | MapShape::Open => Some((-2, 2)),
    }
}

/// Iterate valid staggered columns on `row` within `min_col..=max_col` on an Open map.
fn open_row_cols(min_col: i32, max_col: i32, row: u32) -> impl Iterator<Item = i32> {
    let r = row as i32;
    (min_col..=max_col).filter(move |&col| col >= -r && col <= r && (r + col).rem_euclid(2) == 0)
}

/// Populate Open-map lattice slots for `start_row..=end_row` within `min_col..=max_col`.
fn insert_open_slot_rows(
    slots: &mut BTreeMap<String, TileSlot>,
    min_col: i32,
    max_col: i32,
    start_row: u32,
    end_row: u32,
) {
    let (ne_offset, e_offset) = tile_lattice_basis();

    for row in start_row..=end_row {
        let r = row as i32;
        for col in open_row_cols(min_col, max_col, row) {
            let i = -col;
            let j = (r + col) / 2;
            let coord = HexCoord::new(
                ne_offset.q * i + e_offset.q * j,
                ne_offset.r * i + e_offset.r * j,
            );
            slots.entry(coord.key()).or_insert(TileSlot {
                coord,
                row,
                column: col,
                filled: row == 0 && col == 0,
                slot_tier: None,
            });
        }
    }
}

/// Generate bounded tile slots for an Open map shape (`Open3`, `Open4`, `Open5`/`Open`).
///
/// Tile centers lie on the flower lattice `i * NE + j * E` with `col = -i` (`min_col <= col <= max_col`),
/// forward-bounded by `j >= 0` and `i + j >= 0` (excluding `W`/`SW`/`NW` behind StartingB's coastline).
/// Staggered row index `row = 2*j + i` puts origin at row 0, `NE`/`SE` at row 1, `E` at row 2, etc.
fn generate_open_slots(
    min_col: i32,
    max_col: i32,
    total_tiles: u32,
) -> BTreeMap<String, TileSlot> {
    let row_col_count = |row: u32| open_row_cols(min_col, max_col, row).count() as u32;

    let mut max_row = 0u32;
    let mut cumulative = row_col_count(0);
    while cumulative < total_tiles {
        max_row += 1;
        cumulative += row_col_count(max_row);
    }

    // Add 4 extra rows (2 full staggered periods) for initial board preview; forward
    // exploration beyond this frontier extends rows dynamically via `ensure_open_slot_frontier`.
    max_row += 4;

    let mut slots = BTreeMap::new();
    insert_open_slot_rows(&mut slots, min_col, max_col, 0, max_row);
    slots
}

/// Extend forward rows on Open maps so narrow/sparse exploration corridors are
/// never artificially blocked by the initial preview row count (rulebook bounds
/// Open maps by column width only, with no forward row cap).
pub(crate) fn ensure_open_slot_frontier(map: &mut MapState, shape: MapShape) {
    let Some((min_col, max_col)) = open_map_col_bounds(shape) else {
        return;
    };
    if map.tile_slots.is_empty() {
        return;
    }
    let max_filled_row = map
        .tile_slots
        .values()
        .filter(|s| s.filled)
        .map(|s| s.row)
        .max()
        .unwrap_or(0);
    let max_slot_row = map
        .tile_slots
        .values()
        .map(|s| s.row)
        .max()
        .unwrap_or(0);
    let needed_row = max_filled_row + 4;
    if max_slot_row < needed_row {
        insert_open_slot_rows(
            &mut map.tile_slots,
            min_col,
            max_col,
            max_slot_row + 1,
            needed_row,
        );
    }
}

/// Generate tile slots for a scenario config (handles `MapShape::Predefined` layouts).
pub fn generate_tile_slots_for_config(
    config: &ScenarioConfig,
    total_tiles: u32,
) -> BTreeMap<String, TileSlot> {
    if config.map_shape == MapShape::Predefined {
        return generate_predefined_slots(&config.predefined_layout);
    }
    generate_tile_slots(config.map_shape, total_tiles)
}

/// Generate exact tile slots from a `MapShape::Predefined` layout using the Chiral-A lattice.
fn generate_predefined_slots(layout: &[PredefinedSlotSpec]) -> BTreeMap<String, TileSlot> {
    let mut slots = BTreeMap::new();
    let origin = HexCoord::new(0, 0);
    slots.insert(
        origin.key(),
        TileSlot {
            coord: origin,
            row: 0,
            column: 0,
            filled: true,
            slot_tier: None,
        },
    );
    for spec in layout {
        // Exact inverse of coord = i * (1, -3) + j * (3, -2) (det = 7).
        let i = (-2 * spec.coord.q - 3 * spec.coord.r).div_euclid(7);
        let j = (3 * spec.coord.q + spec.coord.r).div_euclid(7);
        let row = (2 * j + i).max(0) as u32;
        let column = -i;
        slots.insert(
            spec.coord.key(),
            TileSlot {
                coord: spec.coord,
                row,
                column,
                filled: false,
                slot_tier: Some(spec.tier),
            },
        );
    }
    slots
}

/// Generate tile slots for a map shape.
pub fn generate_tile_slots(shape: MapShape, total_tiles: u32) -> BTreeMap<String, TileSlot> {
    if let Some((min_col, max_col)) = open_map_col_bounds(shape) {
        generate_open_slots(min_col, max_col, total_tiles)
    } else {
        generate_wedge_slots(total_tiles)
    }
}

/// Get initial tile placement directions for a map shape.
/// Rulebook: Starting A (Wedge) deals 2 tiles (NE, E); Starting B (Open*) deals 3 tiles (NE, E, SE).
fn initial_tile_directions(shape: MapShape) -> &'static [HexDirection] {
    match shape {
        MapShape::Wedge => &[HexDirection::NE, HexDirection::E],
        MapShape::Open
        | MapShape::Open3
        | MapShape::Open4
        | MapShape::Open5
        | MapShape::Predefined => &[HexDirection::NE, HexDirection::E, HexDirection::SE],
    }
}

/// Errors returned when validating a `CustomMapConfig` against a scenario.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CustomMapConfigError {
    PredefinedMap,
    VolkareScenario,
    FixedTilePool,
    CountrysideOutOfRange { got: u32, min: u32, max: u32 },
    CoreOutOfRange { got: u32, min: u32, max: u32 },
    CityOutOfRange { got: u32, max: u32 },
    CityRequiredForEndTrigger,
    WedgeCoreCapacityExceeded {
        countryside: u32,
        core_and_city: u32,
        max: u32,
    },
}

impl std::fmt::Display for CustomMapConfigError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::PredefinedMap => {
                write!(f, "Custom map overrides are not supported for predefined map layouts.")
            }
            Self::VolkareScenario => {
                write!(f, "Custom map overrides are not supported for Volkare scenarios.")
            }
            Self::FixedTilePool => {
                write!(f, "This scenario uses all available tiles; tile counts cannot be changed.")
            }
            Self::CountrysideOutOfRange { got, min, max } => write!(
                f,
                "Countryside tile count must be between {min} and {max} (got {got})."
            ),
            Self::CoreOutOfRange { got, min, max } => write!(
                f,
                "Core tile count must be between {min} and {max} (got {got})."
            ),
            Self::CityOutOfRange { got, max } => {
                write!(f, "City tile count must be between 0 and {max} (got {got}).")
            }
            Self::CityRequiredForEndTrigger => {
                write!(f, "This scenario requires at least 1 city tile.")
            }
            Self::WedgeCoreCapacityExceeded {
                countryside,
                core_and_city,
                max,
            } => write!(
                f,
                "Wedge map with {countryside} countryside tiles supports at most {max} core+city tiles (got {core_and_city})."
            ),
        }
    }
}

impl std::error::Error for CustomMapConfigError {}

/// Canonicalize legacy `MapShape::Open` to `MapShape::Open5`.
pub fn normalize_map_shape(shape: MapShape) -> MapShape {
    match shape {
        MapShape::Open => MapShape::Open5,
        other => other,
    }
}

/// Maximum total non-city core + city tiles permitted on a `MapShape::Wedge` map
/// for a given countryside tile count.
pub fn max_wedge_core_tiles(countryside: u32, max_core_and_city: u32) -> u32 {
    match countryside {
        0..=1 => 0,
        2 => 1,
        3 => 2,
        4 => 4,
        5 => 3,
        6 => 5,
        _ => max_core_and_city,
    }
}

/// Return only the fields of `custom` that differ from `default_config`, or `None`
/// if the override matches the scenario's defaults.
pub fn normalize_custom_map(
    default_config: &ScenarioConfig,
    custom: &CustomMapConfig,
) -> Option<CustomMapConfig> {
    let default_shape = normalize_map_shape(default_config.map_shape);
    let map_shape = custom
        .map_shape
        .map(normalize_map_shape)
        .filter(|&shape| shape != default_shape);
    let countryside_tile_count = custom
        .countryside_tile_count
        .filter(|&n| n != default_config.countryside_tile_count);
    let core_tile_count = custom
        .core_tile_count
        .filter(|&n| n != default_config.core_tile_count);
    let city_tile_count = custom
        .city_tile_count
        .filter(|&n| n != default_config.city_tile_count);

    if map_shape.is_none()
        && countryside_tile_count.is_none()
        && core_tile_count.is_none()
        && city_tile_count.is_none()
    {
        None
    } else {
        Some(CustomMapConfig {
            map_shape,
            countryside_tile_count,
            core_tile_count,
            city_tile_count,
        })
    }
}

/// Validate `custom` against `config` and apply resolved map overrides only if every check passes.
pub fn validate_and_apply_custom_map(
    config: &mut ScenarioConfig,
    custom: &CustomMapConfig,
) -> Result<(), CustomMapConfigError> {
    let raw_shape = custom.map_shape.unwrap_or(config.map_shape);
    if config.map_shape == MapShape::Predefined
        || raw_shape == MapShape::Predefined
        || !config.predefined_countryside_tiles.is_empty()
        || !config.predefined_core_tiles.is_empty()
    {
        return Err(CustomMapConfigError::PredefinedMap);
    }
    if config.volkare_return.is_some() || config.volkare_quest.is_some() {
        return Err(CustomMapConfigError::VolkareScenario);
    }

    let shape = normalize_map_shape(raw_shape);
    let countryside = custom
        .countryside_tile_count
        .unwrap_or(config.countryside_tile_count);
    let core = custom.core_tile_count.unwrap_or(config.core_tile_count);
    let city = custom.city_tile_count.unwrap_or(config.city_tile_count);

    if config.use_all_available_tiles
        && (countryside != config.countryside_tile_count
            || core != config.core_tile_count
            || city != config.city_tile_count)
    {
        return Err(CustomMapConfigError::FixedTilePool);
    }

    let bounds = mk_data::tiles::tile_count_bounds_for_config(config);
    let min_countryside = initial_tile_directions(shape).len() as u32;

    if countryside < min_countryside || countryside > bounds.max_countryside {
        return Err(CustomMapConfigError::CountrysideOutOfRange {
            got: countryside,
            min: min_countryside,
            max: bounds.max_countryside,
        });
    }
    if core < bounds.min_core || core > bounds.max_core {
        return Err(CustomMapConfigError::CoreOutOfRange {
            got: core,
            min: bounds.min_core,
            max: bounds.max_core,
        });
    }
    if city > bounds.max_city {
        return Err(CustomMapConfigError::CityOutOfRange {
            got: city,
            max: bounds.max_city,
        });
    }
    if config.end_trigger != ScenarioEndTrigger::RoundLimit && city == 0 {
        return Err(CustomMapConfigError::CityRequiredForEndTrigger);
    }
    if shape == MapShape::Wedge {
        let max_core_and_city = bounds.max_core.saturating_add(bounds.max_city);
        let max = max_wedge_core_tiles(countryside, max_core_and_city);
        let core_and_city = core.saturating_add(city);
        if core_and_city > max {
            return Err(CustomMapConfigError::WedgeCoreCapacityExceeded {
                countryside,
                core_and_city,
                max,
            });
        }
    }

    if shape != normalize_map_shape(config.map_shape) {
        config.starting_tile = None;
    }
    config.map_shape = shape;
    config.countryside_tile_count = countryside;
    config.core_tile_count = core;
    config.city_tile_count = city;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use mk_data::scenarios::{
        SCENARIO_FIRST_RECONNAISSANCE_3P, SCENARIO_FIRST_RECONNAISSANCE_4P,
        SCENARIO_FULL_CONQUEST_2P,
    };
    use mk_data::tactics::{TACTIC_EARLY_BIRD, TACTIC_THE_RIGHT_MOMENT};

    #[test]
    fn lost_relic_setup_and_refresh_match_each_player_count() {
        use crate::action_pipeline::apply_checked_action;
        use crate::legal_actions::interactive_player_id;
        use crate::undo::UndoStack;
        use mk_data::scenarios::{
            get_scenario, SCENARIO_LOST_RELIC_COMPETITIVE_2P, SCENARIO_LOST_RELIC_COMPETITIVE_3P,
            SCENARIO_LOST_RELIC_COMPETITIVE_4P,
        };
        use mk_data::units::{all_elite_unit_ids, get_unit};
        use mk_types::legal_action::LegalAction;

        let heroes = [Hero::Arythea, Hero::Braevalar, Hero::Tovak, Hero::Goldyx];
        for (n, id, shape, removal) in [
            (2, SCENARIO_LOST_RELIC_COMPETITIVE_2P, MapShape::Open3, TacticRemovalMode::RemoveTwo),
            (3, SCENARIO_LOST_RELIC_COMPETITIVE_3P, MapShape::Open4, TacticRemovalMode::RemoveOne),
            (4, SCENARIO_LOST_RELIC_COMPETITIVE_4P, MapShape::Open5, TacticRemovalMode::None),
        ] {
            let config = get_scenario(id).unwrap();
            assert_eq!((config.min_players, config.max_players), (n as u32, n as u32));
            assert_eq!((config.map_shape, config.tactic_removal_mode), (shape, removal));
            assert!(config.destroyed_cities && config.pvp_enabled && !config.sort_enemies_by_faction);
            assert!(are_faction_tokens_enabled(&config));
            assert_eq!(config.total_rounds, 2);
            let mut state = try_create_multiplayer_game(42, &heroes[..n], config, id).unwrap();
            place_initial_tiles(&mut state);
            assert!(state.dummy_player.is_none());
            assert_eq!(state.map.tiles[0].tile_id, TileId::StartingB);
            assert_eq!(state.map.tiles.len(), 4);
            let tiles = &state.map.tile_deck;
            assert_eq!(tiles.countryside.len(), n + 1);
            assert_eq!(tiles.core.len(), 2 * n - 1);
            assert_eq!(tiles.core.iter().filter(|&&t| mk_data::tiles::is_city_tile(t)).count(), n);
            for player in &state.players {
                assert_eq!((player.level, player.fame, player.reputation), (3, 9, 0));
                assert_eq!((player.armor, player.hand_limit, player.command_tokens), (3, 5, 2));
                assert_eq!(player.relic_pieces, 0);
            }
            assert_eq!(state.players[0].crystals, Crystals { red: 2, ..Default::default() });
            assert_eq!(state.players[1].crystals, Crystals { green: 1, blue: 1, ..Default::default() });
            for &id in all_elite_unit_ids() {
                let unit = get_unit(id).unwrap();
                let present = state.decks.elite_unit_deck.iter().any(|u| u.as_str() == id);
                assert_eq!(present, unit.recruit_sites != [RecruitSite::City], "{id}");
            }
            assert_eq!(state.time_of_day, TimeOfDay::Day);
            assert_eq!(state.source.dice.len(), n + 3);
            assert_eq!(state.offers.units.len(), n + 3);
            let mut undo = UndoStack::new();
            for idx in 0..n {
                assert_eq!(interactive_player_id(&state), Some(&state.players[idx].id));
                let skill = LegalAction::ChooseLevelUpSkill { skill_index: 0, from_common_pool: false };
                let epoch = state.action_epoch;
                apply_checked_action(&mut state, &mut undo, idx, &skill, epoch).unwrap();
                let pick = LegalAction::ChooseLevelUpAdvancedAction {
                    advanced_action_id: state.offers.advanced_actions[0].clone(),
                };
                let epoch = state.action_epoch;
                apply_checked_action(&mut state, &mut undo, idx, &pick, epoch).unwrap();
            }
            assert_eq!(state.offers.common_skills.len(), n);
            assert_eq!(interactive_player_id(&state), Some(&state.players[n - 1].id));
            crate::end_turn::end_round(&mut state);
            assert_eq!(state.time_of_day, TimeOfDay::Night);
            assert_eq!(state.source.dice.len(), n + 3);
            assert_eq!(state.offers.units.len(), n + 3);
        }
    }

    #[test]
    fn lost_relic_rewards_block_tactics_until_both_seats_finish() {
        use crate::action_pipeline::{apply_checked_action, CheckedApplyError};
        use crate::legal_actions::{active_player_id, enumerate_legal_actions, interactive_player_id};
        use crate::undo::UndoStack;
        use mk_data::scenarios::{lost_relic_competitive_2p, SCENARIO_LOST_RELIC_COMPETITIVE_2P};
        use mk_types::legal_action::LegalAction;

        let mut state = create_multiplayer_game(
            42,
            &[Hero::Arythea, Hero::Tovak],
            lost_relic_competitive_2p(),
            SCENARIO_LOST_RELIC_COMPETITIVE_2P,
        );
        place_initial_tiles(&mut state);
        let mut undo = UndoStack::new();
        let hands = [state.players[0].hand.clone(), state.players[1].hand.clone()];
        let first_tactic = LegalAction::SelectTactic { tactic_id: TacticId::from(TACTIC_EARLY_BIRD) };
        let skill = LegalAction::ChooseLevelUpSkill { skill_index: 0, from_common_pool: false };
        let epoch = state.action_epoch;
        assert_eq!(state.current_tactic_selector.as_ref(), Some(&state.players[1].id));
        assert_eq!(interactive_player_id(&state), Some(&state.players[0].id));
        assert_eq!(active_player_id(&state), Some(&state.players[0].id));
        assert!(enumerate_legal_actions(&state, 1).actions.is_empty());
        for illegal in [&first_tactic, &skill] {
            assert_eq!(apply_checked_action(&mut state, &mut undo, 1, illegal, epoch).unwrap_err(),
                CheckedApplyError::ActionNotLegal);
        }
        apply_checked_action(&mut state, &mut undo, 0, &skill, epoch).unwrap();
        let leftover = state.offers.common_skills[0].clone();
        let chosen = state.offers.advanced_actions[0].clone();
        let pick = LegalAction::ChooseLevelUpAdvancedAction { advanced_action_id: chosen.clone() };
        let epoch = state.action_epoch;
        apply_checked_action(&mut state, &mut undo, 0, &pick, epoch).unwrap();
        assert_eq!(state.players[0].deck[0], chosen);
        assert_eq!(interactive_player_id(&state), Some(&state.players[1].id));
        assert!(enumerate_legal_actions(&state, 0).actions.is_empty());
        let bottom = state.offers.advanced_actions.last().unwrap().clone();
        let common = LegalAction::ChooseLevelUpSkill { skill_index: 0, from_common_pool: true };
        let epoch = state.action_epoch;
        assert_eq!(apply_checked_action(&mut state, &mut undo, 1, &first_tactic, epoch).unwrap_err(),
            CheckedApplyError::ActionNotLegal);
        apply_checked_action(&mut state, &mut undo, 1, &common, epoch).unwrap();
        assert_eq!(state.players[1].skills, [leftover]);
        assert_eq!(state.players[1].deck[0], bottom);
        for (player, hand) in state.players.iter().zip(hands) {
            assert_eq!(player.hand, hand);
            assert!(player.pending.is_empty());
        }
        assert_eq!(state.round_phase, RoundPhase::TacticsSelection);
        assert_eq!(state.turn_number, 0);
        let epoch = state.action_epoch;
        apply_checked_action(&mut state, &mut undo, 1, &first_tactic, epoch).unwrap();
        assert_eq!(state.current_tactic_selector.as_ref(), Some(&state.players[0].id));
    }

    #[test]
    fn pre_relic_save_restores_neutral_scenario_and_player_defaults() {
        let state = create_two_player_game(19, Hero::Arythea, Hero::Tovak);
        let save = serde_json::to_value(&state).unwrap();
        for key in ["starting_level", "destroyed_cities", "fame_per_city_tile_explored"] {
            assert!(save["scenario_config"].get(key).is_none());
        }
        for player in save["players"].as_array().unwrap() {
            assert!(player.get("relic_pieces").is_none());
        }
        let restored: GameState = serde_json::from_value(save).unwrap();
        assert_eq!(restored.scenario_config.starting_level, 1);
        assert!(!restored.scenario_config.destroyed_cities);
        assert_eq!(restored.scenario_config.fame_per_city_tile_explored, 0);
        assert!(restored.players.iter().all(|p| p.relic_pieces == 0));
    }

    #[test]
    fn solo_game_creates_valid_state() {
        let state = create_solo_game(42, Hero::Arythea);

        assert_eq!(state.phase, GamePhase::Round);
        assert_eq!(state.time_of_day, TimeOfDay::Day);
        assert_eq!(state.round, 1);
        assert_eq!(state.round_phase, RoundPhase::TacticsSelection);
        assert_eq!(state.players.len(), 1);
        assert_eq!(state.city_level, 1);
        assert!(!state.game_ended);
    }

    #[test]
    fn player_starts_with_correct_stats() {
        let state = create_solo_game(42, Hero::Arythea);
        let player = &state.players[0];

        assert_eq!(player.fame, 0);
        assert_eq!(player.level, 1);
        assert_eq!(player.reputation, 0);
        assert_eq!(player.armor, 2);
        assert_eq!(player.hand_limit, 5);
        assert_eq!(player.command_tokens, 1);
    }

    #[test]
    fn player_has_5_hand_11_deck() {
        let state = create_solo_game(42, Hero::Arythea);
        let player = &state.players[0];

        assert_eq!(player.hand.len(), 5);
        assert_eq!(player.deck.len(), 11);
        assert!(player.discard.is_empty());
    }

    #[test]
    fn player_starts_at_portal() {
        let state = create_solo_game(42, Hero::Arythea);
        let player = &state.players[0];

        assert_eq!(player.position, Some(HexCoord::new(0, 0)));
    }

    #[test]
    fn starting_tile_has_7_hexes() {
        let state = create_solo_game(42, Hero::Arythea);

        assert_eq!(state.map.hexes.len(), 7);
        assert_eq!(state.map.tiles.len(), 1);
        assert_eq!(state.map.tiles[0].tile_id, TileId::StartingA);
    }

    #[test]
    fn place_initial_tiles_adds_countryside() {
        let mut state = create_solo_game(42, Hero::Arythea);
        place_initial_tiles(&mut state);

        // Starting tile (7 hexes) + 2 initial countryside tiles (7 each) = 21 hexes
        assert_eq!(state.map.hexes.len(), 21);
        assert_eq!(state.map.tiles.len(), 3);
        assert_eq!(state.map.tiles[0].tile_id, TileId::StartingA);
        // Initial tiles are placed at NE and E from origin
        assert!(state.map.tiles[1].revealed);
        assert!(state.map.tiles[2].revealed);
    }

    #[test]
    fn portal_hex_exists_on_map() {
        let state = create_solo_game(42, Hero::Arythea);
        let portal_hex = state.map.hexes.get("0,0").unwrap();

        assert_eq!(portal_hex.terrain, Terrain::Plains);
        assert!(portal_hex.site.is_some());
        assert_eq!(
            portal_hex.site.as_ref().unwrap().site_type,
            SiteType::Portal
        );
    }

    #[test]
    fn mana_source_has_3_dice_for_solo() {
        let state = create_solo_game(42, Hero::Arythea);

        assert_eq!(state.source.dice.len(), 3);
        assert_eq!(state.source.dice[0].id.as_str(), "die_0");
        assert_eq!(state.source.dice[1].id.as_str(), "die_1");
        assert_eq!(state.source.dice[2].id.as_str(), "die_2");
    }

    #[test]
    fn mana_source_has_enough_basic_colors() {
        // With 3 dice, at least 2 must be basic (ceil(3/2) = 2)
        for seed in 0..100 {
            let state = create_solo_game(seed, Hero::Arythea);
            let basic_count = state
                .source
                .dice
                .iter()
                .filter(|d| d.color.is_basic())
                .count();
            assert!(
                basic_count >= 2,
                "Seed {} produced only {} basic dice",
                seed,
                basic_count
            );
        }
    }

    #[test]
    fn black_dice_start_depleted_during_day() {
        // Run many seeds to find one with a black die
        for seed in 0..1000 {
            let state = create_solo_game(seed, Hero::Arythea);
            for die in &state.source.dice {
                if die.color == ManaColor::Black {
                    assert!(die.is_depleted, "Seed {} has non-depleted black die", seed);
                }
            }
        }
    }

    #[test]
    fn available_tactics_are_6_day_tactics() {
        let state = create_solo_game(42, Hero::Arythea);

        assert_eq!(state.available_tactics.len(), 6);
        assert_eq!(state.available_tactics[0].as_str(), TACTIC_EARLY_BIRD);
        assert_eq!(state.available_tactics[5].as_str(), TACTIC_THE_RIGHT_MOMENT);
    }

    #[test]
    fn deterministic_same_seed() {
        let state1 = create_solo_game(42, Hero::Arythea);
        let state2 = create_solo_game(42, Hero::Arythea);

        // Same seed → same hand
        assert_eq!(state1.players[0].hand, state2.players[0].hand);
        assert_eq!(state1.players[0].deck, state2.players[0].deck);

        // Same seed → same dice colors
        for (d1, d2) in state1.source.dice.iter().zip(state2.source.dice.iter()) {
            assert_eq!(d1.color, d2.color);
        }
    }

    #[test]
    fn different_seeds_different_hands() {
        let state1 = create_solo_game(42, Hero::Arythea);
        let state2 = create_solo_game(99, Hero::Arythea);

        // Very unlikely (but not impossible) that two different seeds give same hand
        // Just check they can differ — sufficient for a smoke test
        let hands_differ = state1.players[0].hand != state2.players[0].hand;
        let decks_differ = state1.players[0].deck != state2.players[0].deck;
        assert!(
            hands_differ || decks_differ,
            "Seeds 42 and 99 produced identical player cards — extremely unlikely"
        );
    }

    #[test]
    fn all_heroes_produce_valid_game() {
        for hero in [
            Hero::Arythea,
            Hero::Tovak,
            Hero::Goldyx,
            Hero::Norowas,
            Hero::Wolfhawk,
            Hero::Krang,
            Hero::Braevalar,
        ] {
            let state = create_solo_game(42, hero);
            assert_eq!(state.players[0].hero, hero);
            assert_eq!(state.players[0].hand.len(), 5);
            assert_eq!(state.players[0].deck.len(), 11);
        }
    }

    #[test]
    fn rng_counter_advanced_after_setup() {
        let state = create_solo_game(42, Hero::Arythea);
        // RNG should have been used: 15 draws for shuffle + 3+ for dice + offers
        assert!(
            state.rng.counter > 15,
            "RNG counter should be > 15 after setup, got {}",
            state.rng.counter
        );
    }

    #[test]
    fn solo_game_has_aa_offer_and_deck() {
        let state = create_solo_game(42, Hero::Arythea);
        assert_eq!(state.offers.advanced_actions.len(), 3);
        assert_eq!(state.decks.advanced_action_deck.len(), 41); // 44 - 3
    }

    #[test]
    fn solo_game_has_spell_offer_and_deck() {
        let state = create_solo_game(42, Hero::Arythea);
        assert_eq!(state.offers.spells.len(), 3);
        assert_eq!(state.decks.spell_deck.len(), 21); // 24 - 3
    }

    #[test]
    fn solo_game_offers_contain_valid_cards() {
        let state = create_solo_game(42, Hero::Arythea);
        for card_id in &state.offers.advanced_actions {
            assert!(
                mk_data::cards::get_card(card_id.as_str()).is_some(),
                "AA offer card '{}' not found",
                card_id
            );
        }
        for card_id in &state.offers.spells {
            assert!(
                mk_data::cards::get_card(card_id.as_str()).is_some(),
                "Spell offer card '{}' not found",
                card_id
            );
        }
    }

    // =========================================================================
    // Multiplayer game setup tests
    // =========================================================================

    #[test]
    fn two_player_game_creates_valid_state() {
        let state = create_two_player_game(42, Hero::Arythea, Hero::Tovak);

        assert_eq!(state.phase, GamePhase::Round);
        assert_eq!(state.time_of_day, TimeOfDay::Day);
        assert_eq!(state.round, 1);
        assert_eq!(state.round_phase, RoundPhase::TacticsSelection);
        assert_eq!(state.players.len(), 2);
        assert!(!state.game_ended);
        assert!(state.dummy_player.is_none());
    }

    #[test]
    fn two_player_game_has_correct_dice_count() {
        let state = create_two_player_game(42, Hero::Arythea, Hero::Tovak);

        // 2 players + 2 = 4 dice
        assert_eq!(state.source.dice.len(), 4);
    }

    #[test]
    fn two_player_game_has_correct_turn_order() {
        let state = create_two_player_game(42, Hero::Arythea, Hero::Tovak);

        assert_eq!(state.turn_order.len(), 2);
        assert_eq!(state.turn_order[0].as_str(), "player_0");
        assert_eq!(state.turn_order[1].as_str(), "player_1");
    }

    #[test]
    fn two_player_game_tactics_selection_order_reversed() {
        let state = create_two_player_game(42, Hero::Arythea, Hero::Tovak);

        // Last player picks first
        assert_eq!(state.tactics_selection_order.len(), 2);
        assert_eq!(state.tactics_selection_order[0].as_str(), "player_1");
        assert_eq!(state.tactics_selection_order[1].as_str(), "player_0");
        assert_eq!(
            state.current_tactic_selector.as_ref().unwrap().as_str(),
            "player_1"
        );
    }

    #[test]
    fn two_player_game_players_start_at_portal() {
        let state = create_two_player_game(42, Hero::Arythea, Hero::Tovak);

        assert_eq!(state.players[0].position, Some(HexCoord::new(0, 0)));
        assert_eq!(state.players[1].position, Some(HexCoord::new(0, 0)));
    }

    #[test]
    fn two_player_game_players_have_correct_heroes() {
        let state = create_two_player_game(42, Hero::Arythea, Hero::Tovak);

        assert_eq!(state.players[0].hero, Hero::Arythea);
        assert_eq!(state.players[1].hero, Hero::Tovak);
    }

    #[test]
    fn two_player_game_scenario_config() {
        let state = create_two_player_game(42, Hero::Arythea, Hero::Tovak);

        assert_eq!(state.scenario_config.tactic_removal_mode, TacticRemovalMode::RemoveTwo);
        assert_eq!(state.scenario_config.dummy_tactic_order, DummyTacticOrder::None);
    }

    #[test]
    fn three_player_game() {
        let config = mk_data::scenarios::first_reconnaissance_3p();
        let state = create_multiplayer_game(
            42,
            &[Hero::Arythea, Hero::Tovak, Hero::Goldyx],
            config,
            SCENARIO_FIRST_RECONNAISSANCE_3P,
        );

        assert_eq!(state.players.len(), 3);
        assert_eq!(state.source.dice.len(), 5); // 3 + 2
        assert_eq!(state.turn_order.len(), 3);
        assert_eq!(state.tactics_selection_order.len(), 3);
        // Last player picks first
        assert_eq!(state.tactics_selection_order[0].as_str(), "player_2");
        assert_eq!(state.scenario_config.tactic_removal_mode, TacticRemovalMode::RemoveOne);
    }

    #[test]
    fn four_player_game() {
        let config = mk_data::scenarios::first_reconnaissance_4p();
        let state = create_multiplayer_game(
            42,
            &[Hero::Arythea, Hero::Tovak, Hero::Goldyx, Hero::Norowas],
            config,
            SCENARIO_FIRST_RECONNAISSANCE_4P,
        );

        assert_eq!(state.players.len(), 4);
        assert_eq!(state.source.dice.len(), 6); // 4 + 2
        assert_eq!(state.turn_order.len(), 4);
        assert_eq!(state.tactics_selection_order.len(), 4);
        assert_eq!(state.scenario_config.tactic_removal_mode, TacticRemovalMode::None);
    }

    #[test]
    fn multiplayer_deterministic() {
        let state1 = create_two_player_game(42, Hero::Arythea, Hero::Tovak);
        let state2 = create_two_player_game(42, Hero::Arythea, Hero::Tovak);

        assert_eq!(state1.players[0].hand, state2.players[0].hand);
        assert_eq!(state1.players[1].hand, state2.players[1].hand);
    }

    #[test]
    #[should_panic(expected = "Multiplayer requires 2-5 players")]
    fn multiplayer_rejects_one_player() {
        let config = mk_data::scenarios::first_reconnaissance_2p();
        create_multiplayer_game(42, &[Hero::Arythea], config, "test");
    }

    #[test]
    #[should_panic(expected = "Multiplayer requires 2-5 players")]
    fn multiplayer_rejects_six_players() {
        let config = mk_data::scenarios::first_reconnaissance_5p();
        create_multiplayer_game(
            42,
            &[
                Hero::Arythea,
                Hero::Tovak,
                Hero::Goldyx,
                Hero::Norowas,
                Hero::Wolfhawk,
                Hero::Krang,
            ],
            config,
            mk_data::scenarios::SCENARIO_FIRST_RECONNAISSANCE_5P,
        );
    }

    #[test]
    fn more_players_scenarios_setup_and_round_refresh() {
        use mk_data::scenarios::{
            blitz_conquest_5p, first_reconnaissance_5p, full_conquest_5p, full_cooperation_4p,
            SCENARIO_BLITZ_CONQUEST_5P, SCENARIO_FIRST_RECONNAISSANCE_5P,
            SCENARIO_FULL_CONQUEST_5P, SCENARIO_FULL_COOPERATION_4P,
        };
        use mk_data::tiles::{is_city_tile, is_core_tile};
        use mk_types::enums::VolkareCampTileMode;

        let five_heroes = [
            Hero::Arythea,
            Hero::Tovak,
            Hero::Goldyx,
            Hero::Norowas,
            Hero::Wolfhawk,
        ];
        let four_heroes = [Hero::Arythea, Hero::Tovak, Hero::Goldyx, Hero::Norowas];

        // 1. Tile counts, 5th-city CoreVolkare slot, and Round 1 vs Round 2 Source dice / Unit offer.
        for (id, config, heroes, exp_cs, exp_non_city, exp_city, exp_dice_units, exp_shape, exp_dummy) in [
            (
                SCENARIO_FIRST_RECONNAISSANCE_5P,
                first_reconnaissance_5p(),
                &five_heroes[..],
                13usize,
                3usize,
                1usize,
                7usize,
                MapShape::Open5,
                false,
            ),
            (
                SCENARIO_FULL_CONQUEST_5P,
                full_conquest_5p(),
                &five_heroes[..],
                13,
                4,
                5,
                7,
                MapShape::Open5,
                false,
            ),
            (
                SCENARIO_BLITZ_CONQUEST_5P,
                blitz_conquest_5p(),
                &five_heroes[..],
                11,
                4,
                5,
                8,
                MapShape::Open4,
                false,
            ),
            (
                SCENARIO_FULL_COOPERATION_4P,
                full_cooperation_4p(),
                &four_heroes[..],
                12,
                4,
                5,
                6,
                MapShape::Open5,
                true,
            ),
        ] {
            let mut state = create_multiplayer_game(42, heroes, config, id);
            assert_eq!(state.players.len(), heroes.len(), "{id}");
            assert_eq!(state.scenario_config.map_shape, exp_shape, "{id}");
            assert_eq!(state.map.tile_deck.countryside.len(), exp_cs, "{id}");
            assert_eq!(state.map.tile_deck.core.len(), exp_non_city + exp_city, "{id}");
            assert_eq!(state.dummy_player.is_some(), exp_dummy, "{id}");
            assert_eq!(state.source.dice.len(), exp_dice_units, "{id} round 1 dice");
            assert_eq!(state.offers.units.len(), exp_dice_units, "{id} round 1 unit offer");

            let non_city = &state.map.tile_deck.core[..exp_non_city];
            assert!(
                non_city.iter().all(|&t| is_core_tile(t) && !is_city_tile(t) && t != TileId::CoreVolkare),
                "{id} non-city core slots invalid: {non_city:?}"
            );

            let bottom = &state.map.tile_deck.core[exp_non_city..];
            if exp_city == 5 {
                assert_eq!(state.scenario_config.volkare_camp_tile, VolkareCampTileMode::CityReplacementGuaranteed, "{id}");
                assert_eq!(bottom.iter().filter(|&&t| is_city_tile(t)).count(), 4, "{id}");
                assert_eq!(bottom.iter().filter(|&&t| t == TileId::CoreVolkare).count(), 1, "{id}");
            } else {
                assert_eq!(bottom.len(), 1, "{id}");
                assert!(is_city_tile(bottom[0]), "{id}");
            }

            if exp_dummy {
                let dummy = state.dummy_player.as_ref().expect("4p coop dummy");
                assert!(
                    !heroes.contains(&dummy.hero),
                    "{id} dummy hero {:?} must differ from human heroes",
                    dummy.hero
                );
                assert_eq!(
                    dummy.hero,
                    Hero::Wolfhawk,
                    "{id} with Lost Legion enabled and 4 base heroes taken, dummy must pick Wolfhawk"
                );
                assert_eq!(
                    state.scenario_config.tactic_removal_mode,
                    TacticRemovalMode::None,
                    "{id} 4p cooperative preserves all 6 tactics per Lost Legion rules"
                );
            }

            // Round 1 -> Round 2 refresh preserves player_count + 2 + extra_source_dice / extra_unit_offer_slots.
            crate::end_turn::end_round(&mut state);
            assert_eq!(state.round, 2, "{id}");
            assert_eq!(state.source.dice.len(), exp_dice_units, "{id} round 2 dice");
            assert_eq!(state.offers.units.len(), exp_dice_units, "{id} round 2 unit offer");
        }
    }

    #[test]
    fn full_cooperation_4p_all_five_actors_pick_distinct_tactics_across_six_rounds() {
        use mk_data::scenarios::{full_cooperation_4p, SCENARIO_FULL_COOPERATION_4P};
        use mk_data::tactics::{DAY_TACTIC_IDS, NIGHT_TACTIC_IDS};
        use mk_types::legal_action::LegalAction;

        let four_heroes = [Hero::Arythea, Hero::Tovak, Hero::Goldyx, Hero::Norowas];
        let mut state = create_multiplayer_game(
            42,
            &four_heroes,
            full_cooperation_4p(),
            SCENARIO_FULL_COOPERATION_4P,
        );
        let mut undo = crate::undo::UndoStack::new();

        for expected_round in 1..=6u32 {
            assert_eq!(state.round, expected_round);
            assert_eq!(state.round_phase, RoundPhase::TacticsSelection);
            let expected_pool_size = if expected_round % 2 == 1 {
                DAY_TACTIC_IDS.len()
            } else {
                NIGHT_TACTIC_IDS.len()
            };
            assert_eq!(expected_pool_size, 6);
            assert!(state.removed_tactics.is_empty());

            // Dummy already picked 1 tactic before humans, leaving 5 for 4 humans.
            let dummy_tactic = state
                .dummy_player_tactic
                .clone()
                .expect("dummy must pick before humans in every round");
            assert_eq!(state.available_tactics.len(), 5);
            assert!(!state.available_tactics.contains(&dummy_tactic));

            let mut picked = vec![dummy_tactic];
            for _ in 0..four_heroes.len() {
                let selector = state
                    .current_tactic_selector
                    .clone()
                    .expect("human selector expected");
                let selector_idx = state
                    .players
                    .iter()
                    .position(|p| p.id == selector)
                    .expect("selector player exists");
                let legal = crate::legal_actions::enumerate_legal_actions_with_undo(
                    &state,
                    selector_idx,
                    &undo,
                );
                let chosen = legal
                    .actions
                    .into_iter()
                    .find_map(|a| match a {
                        LegalAction::SelectTactic { tactic_id } => Some(tactic_id),
                        _ => None,
                    })
                    .expect("human must have a selectable tactic");
                assert!(!picked.contains(&chosen), "tactic {chosen:?} picked twice");
                picked.push(chosen.clone());
                crate::action_pipeline::apply_legal_action(
                    &mut state,
                    &mut undo,
                    selector_idx,
                    &LegalAction::SelectTactic { tactic_id: chosen },
                    legal.epoch,
                )
                .expect("select tactic succeeds");
            }
            assert_eq!(picked.len(), 5);
            assert_eq!(state.round_phase, RoundPhase::PlayerTurns);

            if expected_round < 6 {
                let res = crate::end_turn::finish_round(&mut state);
                assert!(
                    matches!(res, crate::end_turn::EndTurnResult::RoundEnded { .. }),
                    "round {expected_round} must transition directly to next round without TacticRemoval, got {res:?}"
                );
            }
        }
    }

    // =========================================================================
    // Tile slot tests
    // =========================================================================

    #[test]
    fn solo_game_has_tile_slots() {
        let state = create_solo_game(42, Hero::Arythea);
        // Wedge shape should produce tile slots
        assert!(
            !state.map.tile_slots.is_empty(),
            "Solo game (Wedge) should have tile slots"
        );
    }

    #[test]
    fn wedge_slots_row_counts() {
        // First Reconnaissance solo: 8 countryside + 2 core = 10 in deck + 1 starting = 11 total
        let state = create_solo_game(42, Hero::Arythea);
        let slots = &state.map.tile_slots;

        // Row 0 = 1 slot (origin), Row 1 = 2 slots, Row 2 = 3 slots, Row 3 = 4 slots
        // Total = 1+2+3+4 = 10. Need 11 tiles → Row 4 = 5 slots → total = 15 slots.
        for row in 0..=4u32 {
            let count = slots.values().filter(|s| s.row == row).count();
            assert_eq!(
                count,
                (row + 1) as usize,
                "Row {} should have {} slots",
                row,
                row + 1
            );
        }
    }

    #[test]
    fn wedge_origin_slot_is_filled() {
        let state = create_solo_game(42, Hero::Arythea);
        let origin_slot = state.map.tile_slots.get("0,0").unwrap();
        assert!(origin_slot.filled, "Origin slot should be pre-filled");
        assert_eq!(origin_slot.row, 0);
        assert_eq!(origin_slot.column, 0);
    }

    #[test]
    fn initial_tiles_mark_slots_filled() {
        let mut state = create_solo_game(42, Hero::Arythea);
        place_initial_tiles(&mut state);

        // NE tile center = (1,-3), E tile center = (3,-2)
        let ne_slot = state.map.tile_slots.get("1,-3").unwrap();
        assert!(ne_slot.filled, "NE initial tile slot should be filled");

        let e_slot = state.map.tile_slots.get("3,-2").unwrap();
        assert!(e_slot.filled, "E initial tile slot should be filled");
    }

    #[test]
    fn wedge_slot_coords_correct() {
        let state = create_solo_game(42, Hero::Arythea);
        let slots = &state.map.tile_slots;

        // Row 1: NE from origin = (1,-3), E from origin = (3,-2)
        let ne = slots.get("1,-3").unwrap();
        assert_eq!(ne.row, 1);
        assert_eq!(ne.column, 0);

        let e = slots.get("3,-2").unwrap();
        assert_eq!(e.row, 1);
        assert_eq!(e.column, 1);

        // Row 2 middle: NE from E = E from NE = (4,-5)
        let mid = slots.get("4,-5").unwrap();
        assert_eq!(mid.row, 2);
        assert_eq!(mid.column, 1);
    }

    // =========================================================================
    // Solo Conquest setup
    // =========================================================================

    fn solo_conquest_game(seed: u32, hero: Hero) -> GameState {
        create_solo_game_with_scenario(
            seed,
            hero,
            mk_data::scenarios::solo_conquest(),
            mk_data::scenarios::SCENARIO_SOLO_CONQUEST,
        )
    }

    #[test]
    fn solo_conquest_creates_solo_game_with_dummy() {
        let state = solo_conquest_game(42, Hero::Arythea);
        assert_eq!(state.scenario_id.as_str(), mk_data::scenarios::SCENARIO_SOLO_CONQUEST);
        assert_eq!(state.players.len(), 1);
        assert!(state.dummy_player.is_some(), "Dummy player initialized");
        assert_eq!(state.turn_order.len(), 2);
        assert_eq!(state.scenario_config.map_shape, MapShape::Wedge);
        assert_eq!(state.scenario_config.total_rounds, 6);
        assert_eq!(state.available_tactics.len(), 6);
    }

    #[test]
    fn solo_conquest_tile_deck_counts() {
        let state = solo_conquest_game(42, Hero::Arythea);
        let deck = &state.map.tile_deck;
        assert_eq!(deck.countryside.len(), 7);
        assert_eq!(deck.core.len(), 4);
        let city_count = deck
            .core
            .iter()
            .filter(|&&t| mk_data::tiles::is_city_tile(t))
            .count();
        assert_eq!(city_count, 2, "2 core city tiles");
        assert_eq!(deck.core.len() - city_count, 2, "2 core non-city tiles");
    }

    #[test]
    fn solo_conquest_removes_competitive_spells() {
        for seed in [1, 42, 999] {
            let state = solo_conquest_game(seed, Hero::Goldyx);
            let spells: Vec<&CardId> = state
                .decks
                .spell_deck
                .iter()
                .chain(state.offers.spells.iter())
                .collect();
            assert_eq!(spells.len(), 24 - mk_data::offers::COMPETITIVE_SPELL_IDS.len());
            for spell in spells {
                assert!(
                    !mk_data::offers::COMPETITIVE_SPELL_IDS.contains(&spell.as_str()),
                    "competitive spell {} should be removed",
                    spell.as_str()
                );
            }
        }
    }

    #[test]
    fn solo_conquest_removes_interactive_skill() {
        for hero in [
            Hero::Arythea,
            Hero::Tovak,
            Hero::Goldyx,
            Hero::Norowas,
            Hero::Wolfhawk,
            Hero::Krang,
            Hero::Braevalar,
        ] {
            let state = solo_conquest_game(42, hero);
            let skills = &state.players[0].remaining_hero_skills;
            assert_eq!(skills.len(), 9, "{hero:?}: 10 skills minus the interactive one");
            assert!(
                skills.iter().all(|s| !mk_data::skills::is_interactive_skill(s.as_str())),
                "{hero:?}: interactive skill should be removed"
            );
        }
    }

    #[test]
    fn first_reconnaissance_keeps_all_spells_and_skills() {
        let state = create_solo_game(42, Hero::Arythea);
        assert_eq!(state.decks.spell_deck.len() + state.offers.spells.len(), 24);
        assert_eq!(state.players[0].remaining_hero_skills.len(), 10);
        assert_eq!(
            state.scenario_id.as_str(),
            mk_data::scenarios::SCENARIO_FIRST_RECONNAISSANCE
        );
    }

    // =========================================================================
    // Expansion hero availability & deck wiring
    // =========================================================================

    fn player_has_card(player: &PlayerState, card_id: &str) -> bool {
        player
            .hand
            .iter()
            .chain(player.deck.iter())
            .any(|c| c.as_str() == card_id)
    }

    #[test]
    fn try_create_solo_game_validates_hero_expansions() {
        let base_config = mk_data::scenarios::first_reconnaissance();
        for (hero, expected_exp) in [
            (Hero::Wolfhawk, ExpansionId::LostLegion),
            (Hero::Krang, ExpansionId::Krang),
            (Hero::Braevalar, ExpansionId::ShadesOfTezla),
        ] {
            let err = try_create_solo_game_with_scenario(
                42,
                hero,
                base_config.clone(),
                mk_data::scenarios::SCENARIO_FIRST_RECONNAISSANCE,
            )
            .unwrap_err();
            assert_eq!(
                err,
                SetupError::Hero(HeroSelectionError::ExpansionNotEnabled {
                    hero,
                    required_expansion: expected_exp,
                })
            );

            let mut enabled_config = base_config.clone();
            enabled_config.enabled_expansions = vec![expected_exp];
            let state = try_create_solo_game_with_scenario(
                42,
                hero,
                enabled_config,
                mk_data::scenarios::SCENARIO_FIRST_RECONNAISSANCE,
            )
            .unwrap();
            assert_eq!(state.players[0].hero, hero);
        }
    }

    #[test]
    fn try_create_multiplayer_game_validates_all_seats() {
        let base_config = mk_data::scenarios::full_conquest_2p();
        let err = try_create_multiplayer_game(
            42,
            &[Hero::Arythea, Hero::Krang],
            base_config.clone(),
            SCENARIO_FULL_CONQUEST_2P,
        )
        .unwrap_err();
        assert_eq!(
            err,
            SetupError::Hero(HeroSelectionError::ExpansionNotEnabled {
                hero: Hero::Krang,
                required_expansion: ExpansionId::Krang,
            })
        );

        let mut enabled_config = base_config;
        enabled_config.enabled_expansions = vec![ExpansionId::Krang];
        let state = try_create_multiplayer_game(
            42,
            &[Hero::Arythea, Hero::Krang],
            enabled_config,
            SCENARIO_FULL_CONQUEST_2P,
        )
        .unwrap();
        assert_eq!(state.players.len(), 2);
        assert_eq!(state.players[1].hero, Hero::Krang);
    }

    #[test]
    fn try_create_multiplayer_game_with_teams_validation() {
        use mk_data::scenarios::{
            full_conquest_4p_teams, SCENARIO_FULL_CONQUEST_4P, SCENARIO_FULL_CONQUEST_4P_TEAMS,
        };
        let heroes_4 = [Hero::Arythea, Hero::Tovak, Hero::Goldyx, Hero::Norowas];

        // Default assignment when None -> [TeamA, TeamB, TeamA, TeamB]
        let default_state = try_create_multiplayer_game_with_teams(
            42,
            &heroes_4,
            None,
            full_conquest_4p_teams(),
            SCENARIO_FULL_CONQUEST_4P_TEAMS,
        )
        .unwrap();
        assert_eq!(
            default_state.players.iter().map(|p| p.team).collect::<Vec<_>>(),
            vec![
                Some(Team::TeamA),
                Some(Team::TeamB),
                Some(Team::TeamA),
                Some(Team::TeamB),
            ]
        );

        // Custom balanced 2v2 assignment
        let custom = [Team::TeamA, Team::TeamA, Team::TeamB, Team::TeamB];
        let custom_state = try_create_multiplayer_game_with_teams(
            42,
            &heroes_4,
            Some(&custom),
            full_conquest_4p_teams(),
            SCENARIO_FULL_CONQUEST_4P_TEAMS,
        )
        .unwrap();
        assert_eq!(
            custom_state.players.iter().map(|p| p.team).collect::<Vec<_>>(),
            custom.into_iter().map(Some).collect::<Vec<_>>()
        );

        // Unbalanced 3v1 rejected
        assert!(matches!(
            try_create_multiplayer_game_with_teams(
                42,
                &heroes_4,
                Some(&[Team::TeamA, Team::TeamA, Team::TeamA, Team::TeamB]),
                full_conquest_4p_teams(),
                SCENARIO_FULL_CONQUEST_4P_TEAMS,
            ),
            Err(SetupError::InvalidTeamAssignment(_))
        ));

        // Non-4p rejected (pass None so player-count validation is isolated)
        assert!(matches!(
            try_create_multiplayer_game_with_teams(
                42,
                &heroes_4[..2],
                None,
                full_conquest_4p_teams(),
                SCENARIO_FULL_CONQUEST_4P_TEAMS,
            ),
            Err(SetupError::InvalidTeamAssignment(_))
        ));

        // Non-team scenario with Some(teams) rejected
        assert!(matches!(
            try_create_multiplayer_game_with_teams(
                42,
                &heroes_4,
                Some(&custom),
                mk_data::scenarios::full_conquest_4p(),
                SCENARIO_FULL_CONQUEST_4P,
            ),
            Err(SetupError::InvalidTeamAssignment(_))
        ));
    }

    #[test]
    fn solo_and_multiplayer_decks_reflect_enabled_expansions() {
        use mk_data::cards::{
            CARD_ARYTHEA_MANA_PULL, CARD_IMPROVISATION, CARD_MANA_DRAW, CARD_TOVAK_INSTINCT,
        };

        let solo_base = create_solo_game(42, Hero::Arythea);
        assert!(player_has_card(&solo_base.players[0], CARD_MANA_DRAW));
        assert!(!player_has_card(&solo_base.players[0], CARD_ARYTHEA_MANA_PULL));

        let mut ll_solo_cfg = mk_data::scenarios::first_reconnaissance();
        ll_solo_cfg.enabled_expansions = vec![ExpansionId::LostLegion];
        let solo_ll = create_solo_game_with_scenario(
            42,
            Hero::Arythea,
            ll_solo_cfg,
            mk_data::scenarios::SCENARIO_FIRST_RECONNAISSANCE,
        );
        assert!(player_has_card(&solo_ll.players[0], CARD_ARYTHEA_MANA_PULL));
        assert!(!player_has_card(&solo_ll.players[0], CARD_MANA_DRAW));

        let mp_base = create_two_player_game(42, Hero::Arythea, Hero::Tovak);
        assert!(player_has_card(&mp_base.players[0], CARD_MANA_DRAW));
        assert!(player_has_card(&mp_base.players[1], CARD_IMPROVISATION));

        let mut ll_mp_cfg = mk_data::scenarios::first_reconnaissance_2p();
        ll_mp_cfg.enabled_expansions = vec![ExpansionId::LostLegion];
        let mp_ll = create_multiplayer_game(
            42,
            &[Hero::Arythea, Hero::Tovak],
            ll_mp_cfg,
            mk_data::scenarios::SCENARIO_FIRST_RECONNAISSANCE_2P,
        );
        assert!(player_has_card(&mp_ll.players[0], CARD_ARYTHEA_MANA_PULL));
        assert!(player_has_card(&mp_ll.players[1], CARD_TOVAK_INSTINCT));
    }

    #[test]
    fn solo_dummy_hero_and_deck_respect_enabled_expansions() {
        use mk_data::cards::{CARD_ARYTHEA_MANA_PULL, CARD_MANA_DRAW};

        for seed in 0..50 {
            let state = create_solo_game(seed, Hero::Tovak);
            let dummy = state.dummy_player.as_ref().unwrap();
            assert!(
                matches!(dummy.hero, Hero::Arythea | Hero::Goldyx | Hero::Norowas),
                "Base game dummy must be base hero, got {:?}",
                dummy.hero
            );
            if dummy.hero == Hero::Arythea {
                assert!(dummy.deck.iter().any(|c| c.as_str() == CARD_MANA_DRAW));
                assert!(!dummy.deck.iter().any(|c| c.as_str() == CARD_ARYTHEA_MANA_PULL));
            }
        }

        let mut ll_cfg = mk_data::scenarios::first_reconnaissance();
        ll_cfg.enabled_expansions = vec![ExpansionId::LostLegion];
        let mut saw_wolfhawk = false;
        let mut saw_arythea_ll = false;
        for seed in 0..80 {
            let state = create_solo_game_with_scenario(
                seed,
                Hero::Tovak,
                ll_cfg.clone(),
                mk_data::scenarios::SCENARIO_FIRST_RECONNAISSANCE,
            );
            let dummy = state.dummy_player.as_ref().unwrap();
            assert!(!matches!(dummy.hero, Hero::Krang | Hero::Braevalar));
            if dummy.hero == Hero::Wolfhawk {
                saw_wolfhawk = true;
            }
            if dummy.hero == Hero::Arythea {
                assert!(dummy.deck.iter().any(|c| c.as_str() == CARD_ARYTHEA_MANA_PULL));
                saw_arythea_ll = true;
            }
        }
        assert!(saw_wolfhawk, "Dummy should be able to pick Wolfhawk with Lost Legion");
        assert!(saw_arythea_ll, "Dummy Arythea should get Mana Pull with Lost Legion");
    }

    #[test]
    fn full_conquest_4p_uses_starting_b_three_initial_tiles_and_open5_slots() {
        let mut state = create_multiplayer_game(
            42,
            &[Hero::Arythea, Hero::Tovak, Hero::Goldyx, Hero::Norowas],
            mk_data::scenarios::full_conquest_4p(),
            mk_data::scenarios::SCENARIO_FULL_CONQUEST_4P,
        );
        assert_eq!(state.map.tiles[0].tile_id, TileId::StartingB);
        assert!(!state.map.tile_slots.is_empty(), "Open5 must generate bounded tile slots");

        place_initial_tiles(&mut state);
        // StartingB + 3 initial countryside tiles (NE, E, SE) = 4 tiles
        assert_eq!(state.map.tiles.len(), 4);
        let placed_centers: Vec<HexCoord> =
            state.map.tiles.iter().map(|t| t.center_coord).collect();
        assert_eq!(
            placed_centers,
            vec![
                HexCoord::new(0, 0),
                HexCoord::new(1, -3),  // NE
                HexCoord::new(3, -2),  // E
                HexCoord::new(2, 1),   // SE
            ]
        );
        for center in &placed_centers {
            let slot = state
                .map
                .tile_slots
                .get(&center.key())
                .unwrap_or_else(|| panic!("missing Open5 slot for initial tile {center}"));
            assert!(slot.filled, "initial tile slot {center} should be marked filled");
        }
    }

    #[test]
    fn open_map_shapes_enforce_column_bounds_and_exclude_back_coastline() {
        for (shape, expected_min_col, expected_max_col) in [
            (MapShape::Open3, -1, 1),
            (MapShape::Open4, -1, 2),
            (MapShape::Open5, -2, 2),
            (MapShape::Open, -2, 2),
        ] {
            let slots = generate_tile_slots(shape, 19);
            let min_col = slots.values().map(|s| s.column).min().unwrap();
            let max_col = slots.values().map(|s| s.column).max().unwrap();
            assert_eq!(
                (min_col, max_col),
                (expected_min_col, expected_max_col),
                "{shape:?} column bounds mismatch"
            );

            // Origin (0,0) is filled; W/SW/NW behind StartingB coastline must never be generated
            assert!(slots.get(&HexCoord::new(0, 0).key()).unwrap().filled);
            for back in [
                HexCoord::new(-3, 2),  // W
                HexCoord::new(-1, 3),  // SW
                HexCoord::new(-2, -1), // NW
            ] {
                assert!(
                    !slots.contains_key(&back.key()),
                    "{shape:?} must not include behind-StartingB coastline slot {back}"
                );
            }
            // Out-of-bounds columns (-3 and +3) must never appear
            assert!(
                slots.values().all(|s| s.column >= expected_min_col && s.column <= expected_max_col),
                "{shape:?} emitted slot outside [{expected_min_col}, {expected_max_col}]"
            );
        }

        // Solo helper also selects StartingB for Open* shapes
        let mut solo_open_cfg = mk_data::scenarios::first_reconnaissance();
        solo_open_cfg.map_shape = MapShape::Open4;
        let solo_open = create_solo_game_with_scenario(
            42,
            Hero::Arythea,
            solo_open_cfg,
            mk_data::scenarios::SCENARIO_FIRST_RECONNAISSANCE,
        );
        assert_eq!(solo_open.map.tiles[0].tile_id, TileId::StartingB);
    }

    fn coop_4p_test_config(
        tactic_removal_mode: TacticRemovalMode,
        dummy_tactic_order: DummyTacticOrder,
        coop_scoring: bool,
    ) -> ScenarioConfig {
        use mk_types::scoring::{
            AchievementMode, AchievementsConfig, BaseScoreMode, ScenarioScoringConfig,
        };
        let mut cfg = mk_data::scenarios::first_reconnaissance_4p();
        cfg.pvp_enabled = false;
        cfg.tactic_removal_mode = tactic_removal_mode;
        cfg.dummy_tactic_order = dummy_tactic_order;
        cfg.scoring_config = coop_scoring.then(|| ScenarioScoringConfig {
            base_score_mode: BaseScoreMode::LowestFame,
            achievements: AchievementsConfig {
                enabled: true,
                mode: AchievementMode::CoopBestOnly,
                overrides: BTreeMap::new(),
            },
            modules: vec![],
        });
        cfg
    }

    #[test]
    fn four_player_cooperative_overrides_tactic_removal_mode_to_none() {
        let four_heroes = [Hero::Arythea, Hero::Tovak, Hero::Goldyx, Hero::Norowas];

        for cfg in [
            coop_4p_test_config(TacticRemovalMode::VoteOne, DummyTacticOrder::BeforeHumans, true),
            coop_4p_test_config(TacticRemovalMode::RemoveOne, DummyTacticOrder::BeforeHumans, false),
            coop_4p_test_config(TacticRemovalMode::AllUsed, DummyTacticOrder::None, true),
        ] {
            let state = create_multiplayer_game(
                42,
                &four_heroes,
                cfg.clone(),
                mk_data::scenarios::SCENARIO_FIRST_RECONNAISSANCE_4P,
            );
            assert_eq!(state.scenario_config.tactic_removal_mode, TacticRemovalMode::None);

            let tried = try_create_multiplayer_game(
                42,
                &four_heroes,
                cfg,
                mk_data::scenarios::SCENARIO_FIRST_RECONNAISSANCE_4P,
            )
            .unwrap();
            assert_eq!(tried.scenario_config.tactic_removal_mode, TacticRemovalMode::None);
        }
    }

    #[test]
    fn three_player_cooperative_preserves_vote_one_tactic_removal_mode() {
        let cfg = coop_4p_test_config(
            TacticRemovalMode::VoteOne,
            DummyTacticOrder::BeforeHumans,
            true,
        );
        let state = create_multiplayer_game(
            42,
            &[Hero::Arythea, Hero::Tovak, Hero::Goldyx],
            cfg,
            SCENARIO_FIRST_RECONNAISSANCE_3P,
        );
        assert_eq!(state.scenario_config.tactic_removal_mode, TacticRemovalMode::VoteOne);
    }

    #[test]
    fn four_player_competitive_preserves_tactic_removal_mode() {
        use mk_types::scoring::{
            AchievementMode, AchievementsConfig, BaseScoreMode, ScenarioScoringConfig,
        };
        let four_heroes = [Hero::Arythea, Hero::Tovak, Hero::Goldyx, Hero::Norowas];

        let mut comp_remove_one = mk_data::scenarios::full_conquest_4p();
        comp_remove_one.pvp_enabled = true;
        comp_remove_one.tactic_removal_mode = TacticRemovalMode::RemoveOne;
        comp_remove_one.scoring_config = Some(ScenarioScoringConfig {
            base_score_mode: BaseScoreMode::IndividualFame,
            achievements: AchievementsConfig {
                enabled: true,
                mode: AchievementMode::Competitive,
                overrides: BTreeMap::new(),
            },
            modules: vec![],
        });
        let state = create_multiplayer_game(
            42,
            &four_heroes,
            comp_remove_one,
            mk_data::scenarios::SCENARIO_FULL_CONQUEST_4P,
        );
        assert_eq!(state.scenario_config.tactic_removal_mode, TacticRemovalMode::RemoveOne);

        let full = create_multiplayer_game(
            42,
            &four_heroes,
            mk_data::scenarios::full_conquest_4p(),
            mk_data::scenarios::SCENARIO_FULL_CONQUEST_4P,
        );
        assert_eq!(full.scenario_config.tactic_removal_mode, TacticRemovalMode::None);

        let blitz = create_multiplayer_game(
            42,
            &four_heroes,
            mk_data::scenarios::blitz_conquest_4p(),
            mk_data::scenarios::SCENARIO_BLITZ_CONQUEST_4P,
        );
        assert_eq!(blitz.scenario_config.tactic_removal_mode, TacticRemovalMode::None);
    }

    #[test]
    fn round_1_night_initializes_tactics_source_ruins_movement_and_garrison_reveal() {
        use mk_data::tactics::{DAY_TACTIC_IDS, NIGHT_TACTIC_IDS};
        use mk_types::ids::EnemyTokenId;

        let expected_night_tactics: Vec<TacticId> =
            NIGHT_TACTIC_IDS.iter().map(|&s| TacticId::from(s)).collect();
        let day_tactics: Vec<TacticId> =
            DAY_TACTIC_IDS.iter().map(|&s| TacticId::from(s)).collect();

        // 1. Both AllNight and Custom starting with Night initialize Night Round 1 (solo & multiplayer).
        let night_sequences = [
            DayNightSequence::AllNight,
            DayNightSequence::Custom {
                pattern: vec![TimeOfDay::Night, TimeOfDay::Day],
            },
        ];
        for seq in &night_sequences {
            let mut solo_cfg = mk_data::scenarios::solo_conquest();
            solo_cfg.day_night_sequence = seq.clone();
            let solo = create_solo_game_with_scenario(
                42,
                Hero::Arythea,
                solo_cfg,
                mk_data::scenarios::SCENARIO_SOLO_CONQUEST,
            );
            assert_eq!(solo.time_of_day, TimeOfDay::Night);
            assert_eq!(solo.available_tactics, expected_night_tactics);
            for day_tactic in &day_tactics {
                assert!(!solo.available_tactics.contains(day_tactic));
            }

            let mut mp_cfg = mk_data::scenarios::full_conquest_2p();
            mp_cfg.day_night_sequence = seq.clone();
            let mp = create_multiplayer_game(
                42,
                &[Hero::Arythea, Hero::Tovak],
                mp_cfg,
                mk_data::scenarios::SCENARIO_FULL_CONQUEST_2P,
            );
            assert_eq!(mp.time_of_day, TimeOfDay::Night);
            assert_eq!(mp.available_tactics, expected_night_tactics);
        }

        // 2. Mana source depletes Gold dice (not Black) across seeds in Night Round 1.
        let mut saw_depleted_gold = false;
        let mut saw_available_black = false;
        for seed in 1..200u32 {
            let mut cfg = mk_data::scenarios::solo_conquest();
            cfg.day_night_sequence = DayNightSequence::AllNight;
            let state = create_solo_game_with_scenario(
                seed,
                Hero::Arythea,
                cfg,
                mk_data::scenarios::SCENARIO_SOLO_CONQUEST,
            );
            for die in &state.source.dice {
                if die.color == ManaColor::Gold {
                    assert!(die.is_depleted, "Gold die must start depleted at Night");
                    saw_depleted_gold = true;
                }
                if die.color == ManaColor::Black {
                    assert!(!die.is_depleted, "Black die must be available at Night");
                    saw_available_black = true;
                }
            }
            if saw_depleted_gold && saw_available_black {
                break;
            }
        }
        assert!(saw_depleted_gold, "test must observe at least one Gold die");
        assert!(saw_available_black, "test must observe at least one Black die");

        // 3. Initial Ancient Ruins placed via place_initial_tiles are face-down at Night and face-up at Day.
        let mut night_cfg = mk_data::scenarios::solo_conquest();
        night_cfg.day_night_sequence = DayNightSequence::AllNight;
        let mut night_state = create_solo_game_with_scenario(
            42,
            Hero::Arythea,
            night_cfg,
            mk_data::scenarios::SCENARIO_SOLO_CONQUEST,
        );
        // Ensure Countryside8 (which has an AncientRuins hex) is dealt as an initial tile.
        night_state
            .map
            .tile_deck
            .countryside
            .retain(|&t| t != TileId::Countryside8);
        night_state
            .map
            .tile_deck
            .countryside
            .insert(0, TileId::Countryside8);
        place_initial_tiles(&mut night_state);

        let night_ruins: Vec<_> = night_state
            .map
            .hexes
            .values()
            .filter(|h| {
                h.site
                    .as_ref()
                    .is_some_and(|s| s.site_type == SiteType::AncientRuins)
            })
            .collect();
        assert!(
            !night_ruins.is_empty(),
            "Countryside8 must place an AncientRuins hex"
        );
        for hex in &night_ruins {
            let token = hex
                .ruins_token
                .as_ref()
                .expect("initial AncientRuins must receive a ruins token");
            assert!(
                !token.is_revealed,
                "initial AncientRuins token must be face-down on Night Round 1"
            );
        }

        // Control: Day Round 1 places the same AncientRuins token face-up.
        let mut day_state = create_solo_game_with_scenario(
            42,
            Hero::Arythea,
            mk_data::scenarios::solo_conquest(),
            mk_data::scenarios::SCENARIO_SOLO_CONQUEST,
        );
        day_state
            .map
            .tile_deck
            .countryside
            .retain(|&t| t != TileId::Countryside8);
        day_state
            .map
            .tile_deck
            .countryside
            .insert(0, TileId::Countryside8);
        place_initial_tiles(&mut day_state);
        for hex in day_state.map.hexes.values().filter(|h| {
            h.site
                .as_ref()
                .is_some_and(|s| s.site_type == SiteType::AncientRuins)
        }) {
            let token = hex
                .ruins_token
                .as_ref()
                .expect("initial AncientRuins must receive a ruins token");
            assert!(
                token.is_revealed,
                "initial AncientRuins token must be face-up on Day Round 1"
            );
        }

        // 4. Night Round 1 movement costs (Forest = 5, Desert = 3) and Keep/MageTower garrison stays unrevealed.
        let player_id = night_state.players[0].id.clone();
        assert_eq!(
            crate::movement::get_effective_terrain_cost(
                Terrain::Forest,
                night_state.time_of_day,
                None,
                &night_state.active_modifiers,
                &player_id,
            ),
            Some(5)
        );
        assert_eq!(
            crate::movement::get_effective_terrain_cost(
                Terrain::Desert,
                night_state.time_of_day,
                None,
                &night_state.active_modifiers,
                &player_id,
            ),
            Some(3)
        );

        let start = HexCoord::new(0, 0);
        let step = HexCoord::new(1, 0);
        let keep_coord = HexCoord::new(2, 0);
        night_state.round_phase = RoundPhase::PlayerTurns;
        night_state.players[0].position = Some(start);
        night_state.players[0].move_points = 10;
        night_state.map.hexes.insert(
            step.key(),
            HexState {
                coord: step,
                terrain: Terrain::Forest,
                tile_id: TileId::StartingA,
                site: None,
                rampaging_enemies: ArrayVec::new(),
                enemies: ArrayVec::new(),
                ruins_token: None,
                shield_tokens: Vec::new(),
            },
        );
        let mut keep_enemies = ArrayVec::new();
        keep_enemies.push(HexEnemy {
            token_id: EnemyTokenId::from(mk_data::enemy_piles::format_enemy_token_id(
                mk_data::enemies::ENEMY_GUARDSMEN,
                1,
            )),
            color: EnemyColor::Gray,
            is_revealed: false,
        });
        night_state.map.hexes.insert(
            keep_coord.key(),
            HexState {
                coord: keep_coord,
                terrain: Terrain::Hills,
                tile_id: TileId::Countryside1,
                site: Some(Site {
                    site_type: SiteType::Keep,
                    owner: None,
                    is_conquered: false,
                    is_burned: false,
                    is_secret: false,
                    city_color: None,
                    mine_color: None,
                    deep_mine_colors: None,
                }),
                rampaging_enemies: ArrayVec::new(),
                enemies: keep_enemies,
                ruins_token: None,
                shield_tokens: Vec::new(),
            },
        );

        let move_res = crate::movement::execute_move(&mut night_state, 0, step).unwrap();
        assert_eq!(move_res.cost, 5, "Forest must cost 5 Move points at Night");
        assert!(
            !night_state.map.hexes[&keep_coord.key()].enemies[0].is_revealed,
            "Keep garrison must stay unrevealed when moving adjacent on Night Round 1"
        );
    }

    #[test]
    fn night_arrival_round_1_source_reroll_toggle_across_200_seeds() {
        let mut saw_gold_no_reroll_solo = false;
        let mut saw_black_no_reroll_solo = false;
        let mut saw_gold_no_reroll_mp = false;
        let mut saw_black_no_reroll_mp = false;

        for seed in 1..=200u32 {
            // 1. NightArrival { reroll_initial_mana: true } guarantees zero Gold and zero Black dice
            //    (and zero depleted dice) on Round 1 in both solo and multiplayer.
            let mut solo_reroll_cfg = mk_data::scenarios::solo_conquest();
            solo_reroll_cfg.day_night_sequence = DayNightSequence::NightArrival {
                reroll_initial_mana: true,
            };
            let solo_reroll = create_solo_game_with_scenario(
                seed,
                Hero::Arythea,
                solo_reroll_cfg,
                mk_data::scenarios::SCENARIO_SOLO_CONQUEST,
            );
            assert_eq!(solo_reroll.time_of_day, TimeOfDay::Night);
            for die in &solo_reroll.source.dice {
                assert!(
                    die.color.is_basic(),
                    "seed {seed}: solo NightArrival(reroll=true) must produce only basic dice, got {:?}",
                    die.color
                );
                assert!(
                    !die.is_depleted,
                    "seed {seed}: solo NightArrival(reroll=true) basic die must not be depleted"
                );
            }

            let mut mp_reroll_cfg = mk_data::scenarios::full_conquest_2p();
            mp_reroll_cfg.day_night_sequence = DayNightSequence::NightArrival {
                reroll_initial_mana: true,
            };
            let mp_reroll = create_multiplayer_game(
                seed,
                &[Hero::Arythea, Hero::Tovak],
                mp_reroll_cfg,
                mk_data::scenarios::SCENARIO_FULL_CONQUEST_2P,
            );
            assert_eq!(mp_reroll.time_of_day, TimeOfDay::Night);
            for die in &mp_reroll.source.dice {
                assert!(
                    die.color.is_basic(),
                    "seed {seed}: multiplayer NightArrival(reroll=true) must produce only basic dice, got {:?}",
                    die.color
                );
                assert!(
                    !die.is_depleted,
                    "seed {seed}: multiplayer NightArrival(reroll=true) basic die must not be depleted"
                );
            }

            // 2. NightArrival { reroll_initial_mana: false } uses standard ceil(dice/2) rules:
            //    Gold starts depleted, Black starts available.
            let mut solo_std_cfg = mk_data::scenarios::solo_conquest();
            solo_std_cfg.day_night_sequence = DayNightSequence::NightArrival {
                reroll_initial_mana: false,
            };
            let solo_std = create_solo_game_with_scenario(
                seed,
                Hero::Arythea,
                solo_std_cfg,
                mk_data::scenarios::SCENARIO_SOLO_CONQUEST,
            );
            let solo_basic = solo_std
                .source
                .dice
                .iter()
                .filter(|d| d.color.is_basic())
                .count();
            assert!(solo_basic >= solo_std.source.dice.len().div_ceil(2));
            for die in &solo_std.source.dice {
                match die.color {
                    ManaColor::Gold => {
                        assert!(die.is_depleted, "Gold must be depleted at Night");
                        saw_gold_no_reroll_solo = true;
                    }
                    ManaColor::Black => {
                        assert!(!die.is_depleted, "Black must be active at Night");
                        saw_black_no_reroll_solo = true;
                    }
                    _ => assert!(!die.is_depleted),
                }
            }

            let mut mp_std_cfg = mk_data::scenarios::full_conquest_2p();
            mp_std_cfg.day_night_sequence = DayNightSequence::NightArrival {
                reroll_initial_mana: false,
            };
            let mp_std = create_multiplayer_game(
                seed,
                &[Hero::Arythea, Hero::Tovak],
                mp_std_cfg,
                mk_data::scenarios::SCENARIO_FULL_CONQUEST_2P,
            );
            let mp_basic = mp_std
                .source
                .dice
                .iter()
                .filter(|d| d.color.is_basic())
                .count();
            assert!(mp_basic >= mp_std.source.dice.len().div_ceil(2));
            for die in &mp_std.source.dice {
                match die.color {
                    ManaColor::Gold => {
                        assert!(die.is_depleted, "Gold must be depleted at Night");
                        saw_gold_no_reroll_mp = true;
                    }
                    ManaColor::Black => {
                        assert!(!die.is_depleted, "Black must be active at Night");
                        saw_black_no_reroll_mp = true;
                    }
                    _ => assert!(!die.is_depleted),
                }
            }
        }

        assert!(
            saw_gold_no_reroll_solo && saw_black_no_reroll_solo,
            "solo NightArrival(reroll=false) must observe both Gold and Black across 200 seeds"
        );
        assert!(
            saw_gold_no_reroll_mp && saw_black_no_reroll_mp,
            "multiplayer NightArrival(reroll=false) must observe both Gold and Black across 200 seeds"
        );
    }

    #[test]
    fn setup_respects_sort_enemies_by_faction_solo_and_multiplayer() {
        use mk_data::scenarios::SCENARIO_FIRST_RECONNAISSANCE;
        let mut cfg = mk_data::scenarios::first_reconnaissance();
        assert!(!cfg.sort_enemies_by_faction);

        let solo_mixed =
            create_solo_game_with_scenario(42, Hero::Arythea, cfg.clone(), SCENARIO_FIRST_RECONNAISSANCE);
        assert!(!solo_mixed.enemy_tokens.is_faction_sorted());

        let mp_mixed = create_multiplayer_game(
            42,
            &[Hero::Arythea, Hero::Tovak],
            cfg.clone(),
            SCENARIO_FIRST_RECONNAISSANCE,
        );
        assert!(!mp_mixed.enemy_tokens.is_faction_sorted());

        cfg.sort_enemies_by_faction = true;
        let solo_sorted =
            create_solo_game_with_scenario(42, Hero::Arythea, cfg.clone(), SCENARIO_FIRST_RECONNAISSANCE);
        assert!(solo_sorted.enemy_tokens.is_faction_sorted());
        assert!(solo_sorted
            .enemy_tokens
            .faction_piles
            .contains_key(&mk_types::enums::Faction::Elementalist));
        assert!(solo_sorted
            .enemy_tokens
            .faction_piles
            .contains_key(&mk_types::enums::Faction::DarkCrusaders));

        let mp_sorted = create_multiplayer_game(
            42,
            &[Hero::Arythea, Hero::Tovak],
            cfg,
            SCENARIO_FIRST_RECONNAISSANCE,
        );
        assert!(mp_sorted.enemy_tokens.is_faction_sorted());
    }

    #[test]
    fn place_initial_tiles_applies_scenario_initial_overlays() {
        use mk_data::scenarios::SCENARIO_FIRST_RECONNAISSANCE;
        let mut cfg = mk_data::scenarios::first_reconnaissance();
        let origin = HexCoord::new(0, 0);
        let neighbor = HexCoord::new(1, 0);
        cfg.initial_overlays = vec![
            ScenarioOverlayPlacement {
                overlay_type: OverlayTileType::HiddenValley,
                coord: origin,
            },
            ScenarioOverlayPlacement {
                overlay_type: OverlayTileType::Graveyard,
                coord: neighbor,
            },
        ];

        let mut state = create_solo_game_with_scenario(
            42,
            Hero::Arythea,
            cfg,
            SCENARIO_FIRST_RECONNAISSANCE,
        );
        assert!(state.map.overlay_tiles.is_empty());

        place_initial_tiles(&mut state);
        assert_eq!(
            crate::movement::get_overlay_at(&state, origin).map(|o| o.overlay_type),
            Some(OverlayTileType::HiddenValley)
        );
        assert_eq!(
            crate::movement::get_effective_site_type(&state, origin),
            Some(SiteType::HiddenValley)
        );
        assert_eq!(
            crate::movement::get_overlay_at(&state, neighbor).map(|o| o.overlay_type),
            Some(OverlayTileType::Graveyard)
        );
        assert_eq!(
            crate::movement::get_effective_site_type(&state, neighbor),
            Some(SiteType::Graveyard)
        );
    }

    #[test]
    fn validate_and_apply_custom_map_enforces_invariants_without_partial_mutation() {
        use mk_data::scenarios::{
            blitz_conquest_2p, conquer_and_hold_2p, druid_nights_4p, druid_nights_epic_2p,
            dungeon_lords_2p, first_reconnaissance, first_reconnaissance_4p, lost_relic_coop_4p,
            mine_liberation_2p, solo_conquest,
        };
        use mk_data::tiles::{MAX_CITY_TILES, MAX_COUNTRYSIDE_TILES, MAX_NON_CITY_CORE_TILES};

        // 1. Pool upper bounds on base-game scenario.
        let mut cfg = solo_conquest();
        assert_eq!(
            validate_and_apply_custom_map(
                &mut cfg,
                &CustomMapConfig {
                    countryside_tile_count: Some(MAX_COUNTRYSIDE_TILES + 1),
                    ..Default::default()
                },
            ),
            Err(CustomMapConfigError::CountrysideOutOfRange {
                got: 12,
                min: 2,
                max: 11,
            })
        );
        assert_eq!(
            validate_and_apply_custom_map(
                &mut cfg,
                &CustomMapConfig {
                    core_tile_count: Some(MAX_NON_CITY_CORE_TILES + 1),
                    ..Default::default()
                },
            ),
            Err(CustomMapConfigError::CoreOutOfRange {
                got: 5,
                min: 0,
                max: 4,
            })
        );
        assert_eq!(
            validate_and_apply_custom_map(
                &mut cfg,
                &CustomMapConfig {
                    city_tile_count: Some(MAX_CITY_TILES + 1),
                    ..Default::default()
                },
            ),
            Err(CustomMapConfigError::CityOutOfRange { got: 5, max: 4 })
        );
        assert_eq!(
            validate_and_apply_custom_map(
                &mut cfg,
                &CustomMapConfig {
                    map_shape: Some(MapShape::Open3),
                    countryside_tile_count: Some(5),
                    core_tile_count: Some(2),
                    city_tile_count: Some(0),
                },
            ),
            Err(CustomMapConfigError::CityRequiredForEndTrigger)
        );
        // Failed validation must leave config unchanged (including on mixed valid+invalid input).
        assert_eq!(cfg.countryside_tile_count, 7);
        assert_eq!(cfg.core_tile_count, 2);
        assert_eq!(cfg.city_tile_count, 2);
        assert_eq!(cfg.map_shape, MapShape::Wedge);

        // 2. Shape-specific countryside minimums (2 for Wedge, 3 for Open*).
        assert!(matches!(
            validate_and_apply_custom_map(
                &mut solo_conquest(),
                &CustomMapConfig {
                    map_shape: Some(MapShape::Open3),
                    countryside_tile_count: Some(2),
                    ..Default::default()
                },
            ),
            Err(CustomMapConfigError::CountrysideOutOfRange {
                got: 2,
                min: 3,
                max: 11,
            })
        ));
        assert!(matches!(
            validate_and_apply_custom_map(
                &mut solo_conquest(),
                &CustomMapConfig {
                    map_shape: Some(MapShape::Wedge),
                    countryside_tile_count: Some(1),
                    ..Default::default()
                },
            ),
            Err(CustomMapConfigError::CountrysideOutOfRange {
                got: 1,
                min: 2,
                max: 11,
            })
        ));

        // 3. City floor for non-RoundLimit scenarios.
        for base in [first_reconnaissance(), solo_conquest(), blitz_conquest_2p()] {
            let mut copy = base;
            assert_eq!(
                validate_and_apply_custom_map(
                    &mut copy,
                    &CustomMapConfig {
                        city_tile_count: Some(0),
                        ..Default::default()
                    },
                ),
                Err(CustomMapConfigError::CityRequiredForEndTrigger)
            );
        }

        // 4. Tight Wedge capacity matrix: C=4, K+City=4 valid; C=2, K+City=2 and C=5, K+City=4 invalid.
        let mut tight_ok = solo_conquest();
        assert!(validate_and_apply_custom_map(
            &mut tight_ok,
            &CustomMapConfig {
                map_shape: Some(MapShape::Wedge),
                countryside_tile_count: Some(4),
                core_tile_count: Some(2),
                city_tile_count: Some(2),
            },
        )
        .is_ok());
        assert_eq!(
            (
                tight_ok.countryside_tile_count,
                tight_ok.core_tile_count,
                tight_ok.city_tile_count
            ),
            (4, 2, 2)
        );
        assert_eq!(
            validate_and_apply_custom_map(
                &mut solo_conquest(),
                &CustomMapConfig {
                    map_shape: Some(MapShape::Wedge),
                    countryside_tile_count: Some(2),
                    core_tile_count: Some(1),
                    city_tile_count: Some(1),
                },
            ),
            Err(CustomMapConfigError::WedgeCoreCapacityExceeded {
                countryside: 2,
                core_and_city: 2,
                max: 1,
            })
        );
        assert_eq!(
            validate_and_apply_custom_map(
                &mut solo_conquest(),
                &CustomMapConfig {
                    map_shape: Some(MapShape::Wedge),
                    countryside_tile_count: Some(5),
                    core_tile_count: Some(2),
                    city_tile_count: Some(2),
                },
            ),
            Err(CustomMapConfigError::WedgeCoreCapacityExceeded {
                countryside: 5,
                core_and_city: 4,
                max: 3,
            })
        );
        assert!(validate_and_apply_custom_map(
            &mut solo_conquest(),
            &CustomMapConfig {
                map_shape: Some(MapShape::Wedge),
                countryside_tile_count: Some(6),
                core_tile_count: Some(3),
                city_tile_count: Some(2),
            },
        )
        .is_ok());

        // 5. Legacy MapShape::Open normalizes to Open5.
        let mut open_cfg = solo_conquest();
        validate_and_apply_custom_map(
            &mut open_cfg,
            &CustomMapConfig {
                map_shape: Some(MapShape::Open),
                countryside_tile_count: Some(3),
                core_tile_count: Some(4),
                city_tile_count: Some(4),
            },
        )
        .unwrap();
        assert_eq!(open_cfg.map_shape, MapShape::Open5);
        assert_eq!(
            normalize_custom_map(
                &first_reconnaissance_4p(),
                &CustomMapConfig {
                    map_shape: Some(MapShape::Open),
                    ..Default::default()
                },
            ),
            None
        );

        // 6. Special scenarios on main: Predefined, use_all_available_tiles, fixed cities, required core,
        //    Lost Legion / Volkare city replacement, and explicit starting_tile clearing on shape switch.
        assert_eq!(
            validate_and_apply_custom_map(
                &mut conquer_and_hold_2p(),
                &CustomMapConfig {
                    map_shape: Some(MapShape::Open3),
                    ..Default::default()
                },
            ),
            Err(CustomMapConfigError::PredefinedMap)
        );
        assert_eq!(
            validate_and_apply_custom_map(
                &mut solo_conquest(),
                &CustomMapConfig {
                    map_shape: Some(MapShape::Predefined),
                    ..Default::default()
                },
            ),
            Err(CustomMapConfigError::PredefinedMap)
        );
        assert_eq!(
            validate_and_apply_custom_map(
                &mut druid_nights_epic_2p(),
                &CustomMapConfig {
                    countryside_tile_count: Some(8),
                    ..Default::default()
                },
            ),
            Err(CustomMapConfigError::FixedTilePool)
        );
        assert!(validate_and_apply_custom_map(
            &mut druid_nights_epic_2p(),
            &CustomMapConfig {
                map_shape: Some(MapShape::Open4),
                ..Default::default()
            },
        )
        .is_ok());
        assert_eq!(
            validate_and_apply_custom_map(
                &mut mine_liberation_2p(),
                &CustomMapConfig {
                    core_tile_count: Some(4),
                    ..Default::default()
                },
            ),
            Err(CustomMapConfigError::CoreOutOfRange {
                got: 4,
                min: 0,
                max: 3,
            })
        );
        assert_eq!(
            validate_and_apply_custom_map(
                &mut dungeon_lords_2p(),
                &CustomMapConfig {
                    core_tile_count: Some(0),
                    ..Default::default()
                },
            ),
            Err(CustomMapConfigError::CoreOutOfRange {
                got: 0,
                min: 1,
                max: 4,
            })
        );

        let mut dn4 = druid_nights_4p();
        assert_eq!(dn4.starting_tile, Some(TileId::StartingB));
        validate_and_apply_custom_map(
            &mut dn4,
            &CustomMapConfig {
                map_shape: Some(MapShape::Wedge),
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(dn4.starting_tile, None);
        assert_eq!(starting_tile_for_config(&dn4), TileId::StartingA);

        let mut dl2 = dungeon_lords_2p();
        assert_eq!(dl2.starting_tile, Some(TileId::StartingA));
        validate_and_apply_custom_map(
            &mut dl2,
            &CustomMapConfig {
                map_shape: Some(MapShape::Open4),
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(dl2.starting_tile, None);
        assert_eq!(starting_tile_for_config(&dl2), TileId::StartingB);

        let mut lr4 = lost_relic_coop_4p();
        validate_and_apply_custom_map(
            &mut lr4,
            &CustomMapConfig {
                map_shape: Some(MapShape::Wedge),
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!((lr4.map_shape, lr4.city_tile_count), (MapShape::Wedge, 5));

        // Volkare's Return / Blitz reject custom map overrides; Quest is Predefined.
        use mk_data::scenarios::{
            blitz_conquest_5p, first_reconnaissance_5p, full_conquest_5p, full_cooperation_4p,
            volkares_quest_1p, volkares_return_1p, volkares_return_blitz_2p,
        };
        assert_eq!(
            validate_and_apply_custom_map(
                &mut volkares_return_1p(),
                &CustomMapConfig {
                    map_shape: Some(MapShape::Wedge),
                    ..Default::default()
                },
            ),
            Err(CustomMapConfigError::VolkareScenario)
        );
        assert_eq!(
            validate_and_apply_custom_map(
                &mut volkares_return_blitz_2p(),
                &CustomMapConfig {
                    countryside_tile_count: Some(5),
                    ..Default::default()
                },
            ),
            Err(CustomMapConfigError::VolkareScenario)
        );
        assert_eq!(
            validate_and_apply_custom_map(
                &mut volkares_quest_1p(),
                &CustomMapConfig {
                    countryside_tile_count: Some(5),
                    ..Default::default()
                },
            ),
            Err(CustomMapConfigError::PredefinedMap)
        );

        // Lost Legion 5p competitive & 4p coop scenarios allow custom map overrides within expanded bounds.
        let fr5_bounds = mk_data::tiles::tile_count_bounds_for_config(&first_reconnaissance_5p());
        assert_eq!((fr5_bounds.max_countryside, fr5_bounds.max_core, fr5_bounds.max_city), (14, 6, 4));
        for cfg_fn in [full_conquest_5p, blitz_conquest_5p, full_cooperation_4p] {
            let mut cfg = cfg_fn();
            let bounds = mk_data::tiles::tile_count_bounds_for_config(&cfg);
            assert_eq!((bounds.max_countryside, bounds.max_core, bounds.max_city), (14, 6, 5));
            validate_and_apply_custom_map(
                &mut cfg,
                &CustomMapConfig {
                    map_shape: Some(MapShape::Open5),
                    countryside_tile_count: Some(14),
                    core_tile_count: Some(6),
                    city_tile_count: Some(5),
                },
            )
            .unwrap();
            assert_eq!(
                (
                    cfg.map_shape,
                    cfg.countryside_tile_count,
                    cfg.core_tile_count,
                    cfg.city_tile_count
                ),
                (MapShape::Open5, 14, 6, 5)
            );
        }
    }

    #[test]
    fn rampage_variant_overrides_starting_reputation_including_blitz_conquest() {
        use crate::commerce::reputation_cost_modifier;
        use mk_data::scenarios::{
            blitz_conquest_2p, first_reconnaissance, SCENARIO_BLITZ_CONQUEST_2P,
            SCENARIO_FIRST_RECONNAISSANCE,
        };

        for (variant, expected_rep, expected_penalty) in [
            (RampageVariant::None, 0, 0),
            (RampageVariant::Rampage, -2, 1),
            (RampageVariant::MoreRampage, -4, 2),
        ] {
            let mut solo_cfg = first_reconnaissance();
            solo_cfg.rampage_variant = variant;
            assert_eq!(effective_starting_reputation(&solo_cfg), expected_rep);
            let solo = create_solo_game_with_scenario(
                7,
                Hero::Arythea,
                solo_cfg,
                SCENARIO_FIRST_RECONNAISSANCE,
            );
            assert_eq!(solo.players[0].reputation, expected_rep);
            assert_eq!(reputation_cost_modifier(solo.players[0].reputation), expected_penalty);
        }

        // Blitz Conquest defaults to +2 Reputation; Rampage! variants MUST override to -2 / -4
        // rather than subtracting from +2.
        for (variant, expected_rep, expected_penalty) in [
            (RampageVariant::None, 2, -1),
            (RampageVariant::Rampage, -2, 1),
            (RampageVariant::MoreRampage, -4, 2),
        ] {
            let mut blitz_cfg = blitz_conquest_2p();
            blitz_cfg.rampage_variant = variant;
            assert_eq!(effective_starting_reputation(&blitz_cfg), expected_rep);
            let mp = create_multiplayer_game(
                7,
                &[Hero::Arythea, Hero::Tovak],
                blitz_cfg,
                SCENARIO_BLITZ_CONQUEST_2P,
            );
            for player in &mp.players {
                assert_eq!(player.reputation, expected_rep);
                assert_eq!(reputation_cost_modifier(player.reputation), expected_penalty);
            }
        }
    }
}
