//! Undo checkpoint tests for hidden-information reveals and RNG outcomes (#803).

use mk_data::cards::{
    CARD_BANNER_OF_COMMAND, CARD_BLOOD_OF_ANCIENTS, CARD_BLOOD_RAGE, CARD_BOOK_OF_WISDOM,
    CARD_BURNING_SHIELD, CARD_CALL_TO_ARMS, CARD_CHILL, CARD_CURE, CARD_ENDLESS_GEM_POUCH,
    CARD_FIREBALL, CARD_HORN_OF_WRATH, CARD_MANA_MELTDOWN, CARD_MANA_STORM, CARD_MARCH,
    CARD_MEDITATION, CARD_MYSTERIOUS_BOX, CARD_RAGE, CARD_REFRESHING_WALK, CARD_RUBY_RING,
    CARD_RUSH_OF_ADRENALINE, CARD_SHIELD_BASH, CARD_SOUL_HARVESTER, CARD_SWIFTNESS,
    CARD_SWORD_OF_JUSTICE, CARD_TRAINING, CARD_TRANQUILITY, CARD_WOUND,
};
use mk_data::enemies::{
    ENEMY_CORRUPTED_PRIESTS, ENEMY_CROSSBOWMEN, ENEMY_GARGOYLE, ENEMY_MEDUSA, ENEMY_ORC_SUMMONERS,
    ENEMY_PROWLERS, ENEMY_SHROUDED_NECROMANCERS,
};
use mk_data::enemy_piles::format_enemy_token_id;
use mk_data::skills::{
    SKILL_GOLDYX_SOURCE_OPENING, SKILL_KRANG_REGENERATE, SKILL_TOVAK_I_FEEL_NO_PAIN,
    SKILL_TOVAK_MOTIVATION, SKILL_WOLFHAWK_DUELING,
};
use mk_data::scenarios::{apply_volkare_difficulty, get_scenario, SCENARIO_VOLKARES_RETURN_2P};
use mk_data::unit_offers::{refresh_unit_offer, unit_offer_size};
use mk_data::units::{
    UNIT_FORESTERS, UNIT_HERBALIST, UNIT_MAGIC_FAMILIARS, UNIT_PEASANTS, UNIT_SCOUTS,
};
use mk_engine::{
    action_pipeline::apply_legal_action,
    combat::{build_combat_enemy, execute_enter_combat},
    legal_actions::enumerate_legal_actions_with_undo,
    setup::{create_multiplayer_game, create_solo_game, create_two_player_game, place_initial_tiles},
    undo::UndoStack,
};
use mk_types::{
    enums::{
        BasicManaColor, CombatContext, CombatPhase, CombatType, EnemyColor, Hero, ManaColor,
        RoundPhase, SiteType, Terrain, TimeOfDay, UnitState, VolkareCombatLevel, VolkareRaceLevel,
    },
    hex::HexCoord,
    ids::{
        CardId, CombatInstanceId, EnemyId, EnemyTokenId, ModifierId, RuinsTokenId, SkillId,
        SourceDieId, UnitId, UnitInstanceId,
    },
    legal_action::LegalAction,
    modifier::{
        ActiveModifier, BurningShieldMode, EnemyStat, ModifierDuration, ModifierEffect,
        ModifierScope, ModifierSource,
    },
    state::{
        CombatEnemyOrigin, CombatState, GameState, HexEnemy, HexState, ManaToken, ManaTokenSource,
        PlayerFlags, PlayerUnit, RuinsToken, Site, SourceDie, VolkareDifficultyConfig,
        MAX_HEX_ENEMIES,
    },
};

const SCOUTS_INSTANCE_ID: &str = "unit_0";
const MOD_BURNING_SHIELD_ID: &str = "test_burning_shield";
const MOD_SHIELD_BASH_ID: &str = "test_shield_bash";
const MOD_SOUL_HARVESTER_ID: &str = "test_soul_harvester";
const MOD_FAME_PER_ENEMY_ID: &str = "test_fame_per_enemy";
const MOD_DEFEAT_IF_BLOCKED_ID: &str = "test_defeat_if_blocked";
const MOD_DUELING_TARGET_ID: &str = "test_dueling_target";
const COOP_ENEMY_0_ID: &str = "enemy_0";
const COOP_ENEMY_1_ID: &str = "enemy_1";
const MISSING_ENEMY_ID: &str = "enemy_missing";
const PEASANTS_INSTANCE_ID: &str = "unit_peasants_0";
const ALTAR_BLUE_RUINS_ID: &str = "altar_blue";
const DIE_A_ID: &str = "die_a";
const DIE_B_ID: &str = "die_b";

fn base_playing_state(hero: Hero) -> GameState {
    let mut state = create_solo_game(42, hero);
    state.round_phase = RoundPhase::PlayerTurns;
    state.source.dice.clear();
    state.players[0].deck = vec![CardId::from(CARD_RAGE), CardId::from(CARD_SWIFTNESS)];
    state
}

fn assert_undo_blocked(state: &GameState, undo: &UndoStack, context: &str) {
    assert!(
        !undo.can_undo(),
        "{context}: undo stack should be cleared after revealing hidden info or RNG",
    );
    let legal = enumerate_legal_actions_with_undo(state, 0, undo);
    assert!(
        !legal
            .actions
            .iter()
            .any(|action| matches!(action, LegalAction::Undo)),
        "{context}: LegalAction::Undo must not be offered",
    );
}

#[test]
fn skill_card_draws_clear_undo_stack() {
    // 1. Motivation draws 2 cards via UseSkill -> EffectQueue
    let mut state = base_playing_state(Hero::Tovak);
    state.players[0].hand = vec![CardId::from(CARD_MARCH)];
    state.players[0]
        .skills
        .push(SkillId::from(SKILL_TOVAK_MOTIVATION));
    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::UseSkill {
            skill_id: SkillId::from(SKILL_TOVAK_MOTIVATION),
        },
        epoch,
    )
    .unwrap();
    assert_eq!(state.players[0].hand.len(), 3);
    assert_undo_blocked(&state, &undo, "Motivation draw");

    // 2. I Feel No Pain with 1 wound in hand auto-discards and immediately draws 1 card
    let mut state = base_playing_state(Hero::Tovak);
    state.players[0].hand = vec![CardId::from(CARD_WOUND)];
    state.players[0]
        .skills
        .push(SkillId::from(SKILL_TOVAK_I_FEEL_NO_PAIN));
    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::UseSkill {
            skill_id: SkillId::from(SKILL_TOVAK_I_FEEL_NO_PAIN),
        },
        epoch,
    )
    .unwrap();
    assert_eq!(state.players[0].hand, vec![CardId::from(CARD_RAGE)]);
    assert_undo_blocked(&state, &undo, "I Feel No Pain single-card draw");
}

#[test]
fn regenerate_bonus_draw_clears_undo_stack() {
    // Single mana source (auto-resolve via UseSkill) with matching Red bonus color draws 1 card
    let mut state = base_playing_state(Hero::Krang);
    state.players[0].hand = vec![CardId::from(CARD_WOUND)];
    state.players[0]
        .skills
        .push(SkillId::from(SKILL_KRANG_REGENERATE));
    state.players[0].pure_mana.push(ManaToken {
        color: ManaColor::Red,
        source: ManaTokenSource::Effect,
        cannot_power_spells: false,
    });
    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::UseSkill {
            skill_id: SkillId::from(SKILL_KRANG_REGENERATE),
        },
        epoch,
    )
    .unwrap();
    assert_eq!(state.players[0].hand, vec![CardId::from(CARD_RAGE)]);
    assert_undo_blocked(&state, &undo, "Regenerate auto-resolve bonus draw");

    // Multiple mana sources (ResolveChoice) picking Red bonus color draws 1 card
    let mut state = base_playing_state(Hero::Krang);
    state.players[0].hand = vec![CardId::from(CARD_WOUND)];
    state.players[0]
        .skills
        .push(SkillId::from(SKILL_KRANG_REGENERATE));
    state.players[0].pure_mana = vec![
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
    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::UseSkill {
            skill_id: SkillId::from(SKILL_KRANG_REGENERATE),
        },
        epoch,
    )
    .unwrap();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ResolveChoice { choice_index: 0 },
        epoch,
    )
    .unwrap();
    assert_eq!(state.players[0].hand, vec![CardId::from(CARD_RAGE)]);
    assert_undo_blocked(&state, &undo, "Regenerate choice bonus draw");
}

#[test]
fn cure_and_rush_of_adrenaline_draws_clear_undo_stack() {
    // 1. Cure basic heals wound and draws 1 card
    let mut state = base_playing_state(Hero::Arythea);
    state.players[0].hand = vec![CardId::from(CARD_CURE), CardId::from(CARD_WOUND)];
    state.players[0].pure_mana.push(ManaToken {
        color: ManaColor::Green,
        source: ManaTokenSource::Effect,
        cannot_power_spells: false,
    });
    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_CURE),
        },
        epoch,
    )
    .unwrap();
    assert_eq!(state.players[0].hand, vec![CardId::from(CARD_RAGE)]);
    assert_undo_blocked(&state, &undo, "Cure draw");

    // 2. Rush of Adrenaline retroactive draw when wound was received this turn
    let mut state = base_playing_state(Hero::Arythea);
    state.players[0].hand = vec![
        CardId::from(CARD_RUSH_OF_ADRENALINE),
        CardId::from(CARD_WOUND),
    ];
    state.players[0].wounds_received_this_turn.hand = 1;
    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_RUSH_OF_ADRENALINE),
        },
        epoch,
    )
    .unwrap();
    assert_eq!(state.players[0].hand.len(), 2);
    assert_undo_blocked(&state, &undo, "Rush of Adrenaline retroactive draw");
}

#[test]
fn scout_peek_clears_undo_stack() {
    let mut state = base_playing_state(Hero::Arythea);
    place_initial_tiles(&mut state);
    state.players[0].units.push(PlayerUnit {
        instance_id: UnitInstanceId::from(SCOUTS_INSTANCE_ID),
        unit_id: UnitId::from(UNIT_SCOUTS),
        level: 1,
        state: UnitState::Ready,
        wounded: false,
        poisoned: false,
        used_resistance_this_combat: false,
        used_ability_indices: Vec::new(),
        mana_token: None,
    });
    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ActivateUnit {
            unit_instance_id: UnitInstanceId::from(SCOUTS_INSTANCE_ID),
            ability_index: 1,
        },
        epoch,
    )
    .unwrap();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ResolveChoice { choice_index: 0 },
        epoch,
    )
    .unwrap();
    assert_undo_blocked(&state, &undo, "ScoutPeek choice");
}

#[test]
fn move_revealing_garrison_or_ruins_clears_undo_stack() {
    // 1. Moving adjacent to an unrevealed Keep during Day reveals its garrison
    let mut state = base_playing_state(Hero::Arythea);
    state.time_of_day = TimeOfDay::Day;
    let start = HexCoord::new(0, 0);
    let step = HexCoord::new(1, 0);
    let keep_coord = HexCoord::new(2, 0);
    state.players[0].position = Some(start);
    state.players[0].move_points = 10;
    state.map.hexes.insert(
        step.key(),
        HexState {
            coord: step,
            terrain: Terrain::Plains,
            tile_id: state.map.tiles[0].tile_id,
            site: None,
            rampaging_enemies: Default::default(),
            enemies: Default::default(),
            ruins_token: None,
            shield_tokens: Vec::new(),
        },
    );
    let mut keep_enemies = arrayvec::ArrayVec::<HexEnemy, MAX_HEX_ENEMIES>::new();
    keep_enemies.push(HexEnemy {
        token_id: EnemyTokenId::from(format_enemy_token_id(ENEMY_CROSSBOWMEN, 1)),
        color: EnemyColor::Gray,
        is_revealed: false,
    });
    state.map.hexes.insert(
        keep_coord.key(),
        HexState {
            coord: keep_coord,
            terrain: Terrain::Plains,
            tile_id: state.map.tiles[0].tile_id,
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
            rampaging_enemies: Default::default(),
            enemies: keep_enemies,
            ruins_token: None,
            shield_tokens: Vec::new(),
        },
    );
    let mut undo = UndoStack::new();
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let move_action = legal
        .actions
        .iter()
        .find(|a| matches!(a, LegalAction::Move { target, .. } if *target == step))
        .unwrap()
        .clone();
    apply_legal_action(&mut state, &mut undo, 0, &move_action, legal.epoch).unwrap();
    assert!(state.map.hexes[&keep_coord.key()].enemies[0].is_revealed);
    assert_undo_blocked(&state, &undo, "Move revealing adjacent Keep garrison");

    // 2. Moving onto an unrevealed Ruins hex reveals the ruins token
    let mut state = base_playing_state(Hero::Arythea);
    state.time_of_day = TimeOfDay::Night;
    state.players[0].position = Some(start);
    state.players[0].move_points = 10;
    state.map.hexes.insert(
        step.key(),
        HexState {
            coord: step,
            terrain: Terrain::Plains,
            tile_id: state.map.tiles[0].tile_id,
            site: Some(Site {
                site_type: SiteType::AncientRuins,
                owner: None,
                is_conquered: false,
                is_burned: false,
                is_secret: false,
                city_color: None,
                mine_color: None,
                deep_mine_colors: None,
            }),
            rampaging_enemies: Default::default(),
            enemies: Default::default(),
            ruins_token: Some(RuinsToken {
                token_id: RuinsTokenId::from(ALTAR_BLUE_RUINS_ID),
                is_revealed: false,
            }),
            shield_tokens: Vec::new(),
        },
    );
    let mut undo = UndoStack::new();
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let move_action = legal
        .actions
        .iter()
        .find(|a| matches!(a, LegalAction::Move { target, .. } if *target == step))
        .unwrap()
        .clone();
    apply_legal_action(&mut state, &mut undo, 0, &move_action, legal.epoch).unwrap();
    assert!(
        state.map.hexes[&step.key()]
            .ruins_token
            .as_ref()
            .unwrap()
            .is_revealed
    );
    assert_undo_blocked(&state, &undo, "Move revealing face-down ruins token");
}

#[test]
fn offer_deck_replenish_and_mysterious_box_clear_undo_stack() {
    // 1. Mysterious Box reveals top artifact from decks.artifact_deck
    let mut state = base_playing_state(Hero::Arythea);
    state.players[0].hand = vec![CardId::from(CARD_MYSTERIOUS_BOX)];
    state.offers.artifacts.clear();
    state.decks.artifact_deck = vec![CardId::from(CARD_RUBY_RING)];
    state.decks.artifact_deck_initialized = true;
    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_MYSTERIOUS_BOX),
        },
        epoch,
    )
    .unwrap();
    assert_undo_blocked(&state, &undo, "Mysterious Box artifact reveal");

    // 2. Training replenishing AA offer from non-empty AA deck
    let mut state = base_playing_state(Hero::Arythea);
    state.players[0].hand = vec![CardId::from(CARD_TRAINING), CardId::from(CARD_MARCH)];
    state.offers.advanced_actions = vec![CardId::from(CARD_REFRESHING_WALK)];
    state.decks.advanced_action_deck = vec![CardId::from(CARD_BLOOD_RAGE)];
    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_TRAINING),
        },
        epoch,
    )
    .unwrap();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ResolveTraining { selection_index: 0 },
        epoch,
    )
    .unwrap();
    assert_undo_blocked(&state, &undo, "Training AA offer deck replenish");

    // 3. Book of Wisdom replenishing AA offer from non-empty AA deck
    let mut state = base_playing_state(Hero::Arythea);
    state.players[0].hand = vec![CardId::from(CARD_BOOK_OF_WISDOM), CardId::from(CARD_MARCH)];
    state.offers.advanced_actions = vec![CardId::from(CARD_REFRESHING_WALK)];
    state.decks.advanced_action_deck = vec![CardId::from(CARD_BLOOD_RAGE)];
    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_BOOK_OF_WISDOM),
        },
        epoch,
    )
    .unwrap();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ResolveBookOfWisdom { selection_index: 0 },
        epoch,
    )
    .unwrap();
    assert_undo_blocked(&state, &undo, "Book of Wisdom AA offer deck replenish");

    // 4. Call to Arms powered (FreeRecruit) does not replenish unit offer mid-round, so undo remains allowed
    let mut state = base_playing_state(Hero::Arythea);
    state.time_of_day = TimeOfDay::Night;
    state.players[0].hand = vec![CardId::from(CARD_CALL_TO_ARMS)];
    state.players[0].command_tokens = 2;
    state.offers.units = vec![UnitId::from(UNIT_PEASANTS)];
    state.decks.unit_deck = vec![UnitId::from(UNIT_FORESTERS)];
    state.players[0].pure_mana = vec![
        ManaToken {
            color: ManaColor::White,
            source: ManaTokenSource::Effect,
            cannot_power_spells: false,
        },
        ManaToken {
            color: ManaColor::Black,
            source: ManaTokenSource::Effect,
            cannot_power_spells: false,
        },
    ];
    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardPowered {
            hand_index: 0,
            card_id: CardId::from(CARD_CALL_TO_ARMS),
            mana_color: Some(BasicManaColor::White),
        },
        epoch,
    )
    .unwrap();
    assert_undo_legal(
        &state,
        &undo,
        "Call to Arms powered does not draw from unit_deck",
    );
}

fn call_to_glory_state(offer: &[&str], deck: &[&str]) -> GameState {
    let mut state = base_playing_state(Hero::Arythea);
    state.time_of_day = TimeOfDay::Night;
    state.players[0].hand = vec![CardId::from(CARD_CALL_TO_ARMS)];
    state.players[0].command_tokens = 2;
    state.offers.units = offer.iter().map(|id| UnitId::from(*id)).collect();
    state.decks.unit_deck = deck.iter().map(|id| UnitId::from(*id)).collect();
    state.decks.elite_unit_deck.clear();
    state.players[0].pure_mana = vec![
        ManaToken {
            color: ManaColor::White,
            source: ManaTokenSource::Effect,
            cannot_power_spells: false,
        },
        ManaToken {
            color: ManaColor::Black,
            source: ManaTokenSource::Effect,
            cannot_power_spells: false,
        },
    ];
    state
}

fn assert_undo_legal(state: &GameState, undo: &UndoStack, context: &str) {
    assert!(
        undo.can_undo(),
        "{context}: undo stack should remain undoable"
    );
    let legal = enumerate_legal_actions_with_undo(state, 0, undo);
    assert!(
        legal
            .actions
            .iter()
            .any(|action| matches!(action, LegalAction::Undo)),
        "{context}: LegalAction::Undo must be offered"
    );
}

#[test]
fn free_recruit_call_to_glory_single_unit_no_replenish_and_undoable() {
    let mut state = call_to_glory_state(&[UNIT_PEASANTS], &[UNIT_FORESTERS, UNIT_HERBALIST]);
    let pre_cast = state.clone();
    let mut undo = UndoStack::new();

    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let action = LegalAction::PlayCardPowered {
        hand_index: 0,
        card_id: CardId::from(CARD_CALL_TO_ARMS),
        mana_color: Some(BasicManaColor::White),
    };
    assert!(legal.actions.contains(&action));
    apply_legal_action(&mut state, &mut undo, 0, &action, legal.epoch).unwrap();

    assert_eq!(state.players[0].units.len(), 1);
    assert_eq!(state.players[0].units[0].unit_id, UnitId::from(UNIT_PEASANTS));
    assert!(
        state.offers.units.is_empty(),
        "Call to Glory must not replenish unit offer mid-round"
    );
    assert_eq!(
        state.decks.unit_deck,
        vec![UnitId::from(UNIT_FORESTERS), UnitId::from(UNIT_HERBALIST)],
        "unit_deck must remain untouched"
    );
    assert!(state.decks.elite_unit_deck.is_empty());
    assert_undo_legal(&state, &undo, "Call to Glory single-unit auto-select");

    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::Undo, legal.epoch).unwrap();
    assert_eq!(state.offers.units, pre_cast.offers.units);
    assert_eq!(state.decks.unit_deck, pre_cast.decks.unit_deck);
    assert_eq!(state.players[0].units.len(), pre_cast.players[0].units.len());
    assert_eq!(state.players[0].hand, pre_cast.players[0].hand);
    assert_eq!(state.players[0].pure_mana, pre_cast.players[0].pure_mana);
}

#[test]
fn free_recruit_call_to_glory_multiple_units_no_replenish_and_undoable() {
    let mut state = call_to_glory_state(
        &[UNIT_MAGIC_FAMILIARS, UNIT_PEASANTS, UNIT_FORESTERS],
        &[UNIT_HERBALIST, UNIT_SCOUTS],
    );
    let pre_cast = state.clone();
    let mut undo = UndoStack::new();

    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let cast = LegalAction::PlayCardPowered {
        hand_index: 0,
        card_id: CardId::from(CARD_CALL_TO_ARMS),
        mana_color: Some(BasicManaColor::White),
    };
    assert!(legal.actions.contains(&cast));
    apply_legal_action(&mut state, &mut undo, 0, &cast, legal.epoch).unwrap();

    // UNIT_MAGIC_FAMILIARS is restricted_from_free_recruit, so choice_index 1 is UNIT_FORESTERS.
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let pick = LegalAction::ResolveChoice { choice_index: 1 };
    assert!(legal.actions.contains(&pick));
    apply_legal_action(&mut state, &mut undo, 0, &pick, legal.epoch).unwrap();

    assert_eq!(state.players[0].units.len(), 1);
    assert_eq!(
        state.players[0].units[0].unit_id,
        UnitId::from(UNIT_FORESTERS)
    );
    assert_eq!(
        state.offers.units,
        vec![UnitId::from(UNIT_MAGIC_FAMILIARS), UnitId::from(UNIT_PEASANTS)],
        "Call to Glory choice must remove only chosen slot without replenishing"
    );
    assert_eq!(
        state.decks.unit_deck,
        vec![UnitId::from(UNIT_HERBALIST), UnitId::from(UNIT_SCOUTS)],
        "unit_deck must remain untouched"
    );
    assert_undo_legal(&state, &undo, "Call to Glory multi-unit ResolveChoice");

    // Undo ResolveChoice
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::Undo, legal.epoch).unwrap();
    assert_eq!(state.offers.units, pre_cast.offers.units);
    assert!(state.players[0].units.is_empty());
    assert_undo_legal(&state, &undo, "Call to Glory back to pre-cast");

    // Undo PlayCardPowered
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::Undo, legal.epoch).unwrap();
    assert_eq!(state.offers.units, pre_cast.offers.units);
    assert_eq!(state.decks.unit_deck, pre_cast.decks.unit_deck);
    assert_eq!(state.players[0].hand, pre_cast.players[0].hand);
    assert_eq!(state.players[0].pure_mana, pre_cast.players[0].pure_mana);
}

#[test]
fn free_recruit_banner_of_command_powered_no_replenish_and_undoable() {
    let mut state = base_playing_state(Hero::Arythea);
    state.players[0].hand = vec![CardId::from(CARD_BANNER_OF_COMMAND)];
    state.players[0].command_tokens = 2;
    state.players[0].fame = 0;
    state.offers.units = vec![UnitId::from(UNIT_PEASANTS), UnitId::from(UNIT_SCOUTS)];
    state.decks.unit_deck = vec![UnitId::from(UNIT_FORESTERS), UnitId::from(UNIT_HERBALIST)];
    let pre_cast = state.clone();
    let mut undo = UndoStack::new();

    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let action = LegalAction::PlayCardPowered {
        hand_index: 0,
        card_id: CardId::from(CARD_BANNER_OF_COMMAND),
        mana_color: None,
    };
    assert!(legal.actions.contains(&action));
    apply_legal_action(&mut state, &mut undo, 0, &action, legal.epoch).unwrap();

    // Pick UNIT_PEASANTS (choice_index 0)
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let pick = LegalAction::ResolveChoice { choice_index: 0 };
    assert!(legal.actions.contains(&pick));
    apply_legal_action(&mut state, &mut undo, 0, &pick, legal.epoch).unwrap();

    assert_eq!(state.players[0].fame, 2);
    assert_eq!(state.players[0].units.len(), 1);
    assert_eq!(state.players[0].units[0].unit_id, UnitId::from(UNIT_PEASANTS));
    assert_eq!(
        state.offers.units,
        vec![UnitId::from(UNIT_SCOUTS)],
        "Banner of Command powered must not replenish unit offer mid-round"
    );
    assert_eq!(
        state.decks.unit_deck,
        vec![UnitId::from(UNIT_FORESTERS), UnitId::from(UNIT_HERBALIST)],
        "unit_deck must remain untouched"
    );
    assert_undo_legal(&state, &undo, "Banner of Command powered");

    // Undo ResolveChoice and PlayCardPowered
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::Undo, legal.epoch).unwrap();
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::Undo, legal.epoch).unwrap();
    assert_eq!(state.players[0].fame, pre_cast.players[0].fame);
    assert_eq!(state.offers.units, pre_cast.offers.units);
    assert_eq!(state.decks.unit_deck, pre_cast.decks.unit_deck);
    assert!(state.players[0].units.is_empty());
    assert_eq!(state.players[0].hand, pre_cast.players[0].hand);
}

#[test]
fn free_recruit_volkare_indecisive_unit_marks_stay_aligned_without_appending_none() {
    let mut cfg = get_scenario(SCENARIO_VOLKARES_RETURN_2P).expect("volkare scenario must exist");
    apply_volkare_difficulty(
        &mut cfg,
        2,
        VolkareDifficultyConfig {
            combat_level: VolkareCombatLevel::Heroic,
            race_level: VolkareRaceLevel::Tight,
        },
    );
    let mut state = create_multiplayer_game(17, &[Hero::Arythea, Hero::Tovak], cfg, SCENARIO_VOLKARES_RETURN_2P);
    place_initial_tiles(&mut state);
    state.round_phase = RoundPhase::PlayerTurns;
    state.time_of_day = TimeOfDay::Night;
    state.source.dice.clear();
    state.players[0].hand = vec![CardId::from(CARD_CALL_TO_ARMS)];
    state.players[0].command_tokens = 2;
    state.players[0].pure_mana = vec![
        ManaToken {
            color: ManaColor::White,
            source: ManaTokenSource::Effect,
            cannot_power_spells: false,
        },
        ManaToken {
            color: ManaColor::Black,
            source: ManaTokenSource::Effect,
            cannot_power_spells: false,
        },
    ];
    state.offers.units = vec![
        UnitId::from(UNIT_PEASANTS),
        UnitId::from(UNIT_FORESTERS),
        UnitId::from(UNIT_HERBALIST),
    ];
    state.decks.unit_deck = vec![UnitId::from(UNIT_SCOUTS)];
    let marks_before = vec![
        Some(ManaColor::Red),
        Some(ManaColor::Blue),
        Some(ManaColor::Green),
    ];
    state.volkare.as_mut().unwrap().indecisive_unit_marks = marks_before;

    let mut undo = UndoStack::new();
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let cast = LegalAction::PlayCardPowered {
        hand_index: 0,
        card_id: CardId::from(CARD_CALL_TO_ARMS),
        mana_color: Some(BasicManaColor::White),
    };
    assert!(legal.actions.contains(&cast));
    apply_legal_action(&mut state, &mut undo, 0, &cast, legal.epoch).unwrap();

    // Pick slot 0 (UNIT_PEASANTS)
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let pick = LegalAction::ResolveChoice { choice_index: 0 };
    assert!(legal.actions.contains(&pick));
    apply_legal_action(&mut state, &mut undo, 0, &pick, legal.epoch).unwrap();

    assert_eq!(
        state.offers.units,
        vec![UnitId::from(UNIT_FORESTERS), UnitId::from(UNIT_HERBALIST)]
    );
    assert_eq!(
        state.volkare.as_ref().unwrap().indecisive_unit_marks,
        vec![Some(ManaColor::Blue), Some(ManaColor::Green)],
        "FreeRecruit must remove only the chosen mark and never append a trailing None mark"
    );
    assert_eq!(state.decks.unit_deck, vec![UnitId::from(UNIT_SCOUTS)]);
    assert_undo_legal(&state, &undo, "Volkare FreeRecruit");
}

#[test]
fn free_recruit_empty_offer_repopulates_on_round_end_refresh() {
    let mut state = call_to_glory_state(
        &[UNIT_PEASANTS],
        &[UNIT_FORESTERS, UNIT_HERBALIST, UNIT_SCOUTS],
    );
    let mut undo = UndoStack::new();

    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let action = LegalAction::PlayCardPowered {
        hand_index: 0,
        card_id: CardId::from(CARD_CALL_TO_ARMS),
        mana_color: Some(BasicManaColor::White),
    };
    assert!(legal.actions.contains(&action));
    apply_legal_action(&mut state, &mut undo, 0, &action, legal.epoch).unwrap();

    assert!(
        state.offers.units.is_empty(),
        "offer must be empty mid-round after taking the last unit via FreeRecruit"
    );

    let expected_size = unit_offer_size(
        state.players.len(),
        state.scenario_config.extra_unit_offer_slots,
    );
    refresh_unit_offer(
        &mut state.offers.units,
        &mut state.decks.unit_deck,
        &mut state.decks.elite_unit_deck,
        expected_size,
        false,
        false,
    );
    assert_eq!(state.offers.units.len(), expected_size);
    assert_eq!(
        state.offers.units,
        vec![
            UnitId::from(UNIT_FORESTERS),
            UnitId::from(UNIT_HERBALIST),
            UnitId::from(UNIT_SCOUTS),
        ]
    );
    assert!(state.decks.unit_deck.is_empty());
}

#[test]
fn rng_die_rolls_and_basic_meditation_clear_undo_stack() {
    // 1. Mana Storm basic rerolls source die
    let mut state = base_playing_state(Hero::Arythea);
    state.players[0].hand = vec![CardId::from(CARD_MANA_STORM)];
    state.source.dice = vec![SourceDie {
        id: SourceDieId::from(DIE_A_ID),
        color: ManaColor::Red,
        is_depleted: false,
        taken_by_player_id: None,
    }];
    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_MANA_STORM),
        },
        epoch,
    )
    .unwrap();
    assert_undo_blocked(&state, &undo, "Mana Storm basic die reroll");

    // 2. Source Opening rerolls chosen source die
    let mut state = base_playing_state(Hero::Goldyx);
    state.players[0]
        .skills
        .push(SkillId::from(SKILL_GOLDYX_SOURCE_OPENING));
    state.source.dice = vec![SourceDie {
        id: SourceDieId::from(DIE_A_ID),
        color: ManaColor::Blue,
        is_depleted: false,
        taken_by_player_id: None,
    }];
    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::UseSkill {
            skill_id: SkillId::from(SKILL_GOLDYX_SOURCE_OPENING),
        },
        epoch,
    )
    .unwrap();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ResolveChoice { choice_index: 1 },
        epoch,
    )
    .unwrap();
    assert_undo_blocked(&state, &undo, "Source Opening die reroll");

    // 3. Basic Meditation randomly selects up to 2 cards from discard
    let mut state = base_playing_state(Hero::Arythea);
    state.players[0].hand = vec![CardId::from(CARD_MEDITATION)];
    state.players[0].discard = vec![
        CardId::from(CARD_MARCH),
        CardId::from(CARD_RAGE),
        CardId::from(CARD_SWIFTNESS),
    ];
    state.players[0].pure_mana.push(ManaToken {
        color: ManaColor::Green,
        source: ManaTokenSource::Effect,
        cannot_power_spells: false,
    });
    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_MEDITATION),
        },
        epoch,
    )
    .unwrap();
    assert_undo_blocked(&state, &undo, "Basic Meditation random discard selection");

    // 4. Endless Gem Pouch (RollForCrystals) rolls mana dice
    let mut state = base_playing_state(Hero::Arythea);
    state.players[0].hand = vec![CardId::from(CARD_ENDLESS_GEM_POUCH)];
    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_ENDLESS_GEM_POUCH),
        },
        epoch,
    )
    .unwrap();
    assert_undo_blocked(&state, &undo, "Endless Gem Pouch RollForCrystals");

    // 4b. Endless Gem Pouch rolling Gold pauses on 4-color crystal choice and stays non-undoable.
    let gold_black_seed = (1u32..10_000)
        .find(|&seed| {
            let mut rng = mk_types::rng::RngState::new(seed);
            let first = ManaColor::roll(&mut rng);
            let second = ManaColor::roll(&mut rng);
            first == ManaColor::Gold && second == ManaColor::Black
        })
        .expect("must find seed rolling (Gold, Black)");
    let mut state = base_playing_state(Hero::Arythea);
    state.rng = mk_types::rng::RngState::new(gold_black_seed);
    let initial_fame = state.players[0].fame;
    state.players[0].hand = vec![CardId::from(CARD_ENDLESS_GEM_POUCH)];
    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_ENDLESS_GEM_POUCH),
        },
        epoch,
    )
    .unwrap();
    assert!(matches!(
        &state.players[0].pending.active,
        Some(mk_types::pending::ActivePending::Choice(pc))
            if pc.options.len() == 4
                && matches!(pc.resolution, mk_types::pending::ChoiceResolution::Standard)
    ));
    assert_undo_blocked(&state, &undo, "Endless Gem Pouch paused on Gold choice");
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let choice_indices: Vec<usize> = legal
        .actions
        .iter()
        .filter_map(|a| match a {
            LegalAction::ResolveChoice { choice_index } => Some(*choice_index),
            _ => None,
        })
        .collect();
    assert_eq!(choice_indices, vec![0, 1, 2, 3]);
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ResolveChoice { choice_index: 0 },
        legal.epoch,
    )
    .unwrap();
    assert!(state.players[0].pending.active.is_none());
    assert_eq!(state.players[0].crystals.red, 1);
    assert_eq!(state.players[0].fame, initial_fame + 1);
    // Undoing the deterministic color choice restores the post-roll prompt, never the die roll.
    assert_undo_allowed(&state, &undo, "Endless Gem Pouch crystal color choice");
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::Undo, legal.epoch).unwrap();
    assert!(matches!(
        &state.players[0].pending.active,
        Some(mk_types::pending::ActivePending::Choice(pc))
            if pc.options.len() == 4
                && matches!(pc.resolution, mk_types::pending::ChoiceResolution::Standard)
    ));
    assert_eq!(state.players[0].crystals.red, 0);
    assert_eq!(state.players[0].fame, initial_fame);
    assert_undo_blocked(
        &state,
        &undo,
        "Endless Gem Pouch after undoing Gold color choice back to post-roll prompt",
    );

    // 5. Horn of Wrath (RollDieForWound) in combat rolls mana dice
    let mut state = base_playing_state(Hero::Arythea);
    state.players[0].hand = vec![CardId::from(CARD_HORN_OF_WRATH)];
    execute_enter_combat(
        &mut state,
        0,
        &[EnemyTokenId::from(format_enemy_token_id(ENEMY_PROWLERS, 1))],
        false,
        None,
        Default::default(),
    )
    .unwrap();
    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_HORN_OF_WRATH),
        },
        epoch,
    )
    .unwrap();
    assert_undo_blocked(&state, &undo, "Horn of Wrath RollDieForWound");
}

fn assert_undo_allowed(state: &GameState, undo: &UndoStack, context: &str) {
    assert!(
        undo.can_undo(),
        "{context}: action without hidden-info reveal should remain undoable",
    );
    let legal = enumerate_legal_actions_with_undo(state, 0, undo);
    assert!(
        legal
            .actions
            .iter()
            .any(|action| matches!(action, LegalAction::Undo)),
        "{context}: LegalAction::Undo should be offered",
    );
}

#[test]
fn tranquility_heal_choice_remains_undoable_while_draw_choice_blocks_undo() {
    // Issue #803 exploit reproduction: playing Tranquility with a wound in hand presents
    // Choice(Heal 1, Draw 1). Picking Heal reveals no hidden info (undoable); picking Draw
    // reveals the top of the deed deck (not undoable).
    let mut state = base_playing_state(Hero::Arythea);
    state.players[0].hand = vec![CardId::from(CARD_TRANQUILITY), CardId::from(CARD_WOUND)];
    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_TRANQUILITY),
        },
        epoch,
    )
    .unwrap();
    assert_undo_allowed(&state, &undo, "Tranquility pending choice before selection");

    // Pick Heal 1 (option 0) -> reversible
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ResolveChoice { choice_index: 0 },
        epoch,
    )
    .unwrap();
    assert!(state.players[0].hand.is_empty());
    assert_undo_allowed(&state, &undo, "Tranquility Heal option");

    // Undo back to pending choice, then pick Draw 1 (option 1) -> irreversible!
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::Undo, epoch).unwrap();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ResolveChoice { choice_index: 1 },
        epoch,
    )
    .unwrap();
    assert_eq!(
        state.players[0].hand,
        vec![CardId::from(CARD_WOUND), CardId::from(CARD_RAGE)]
    );
    assert_undo_blocked(&state, &undo, "Tranquility Draw option");
}

#[test]
fn non_revealing_actions_remain_reversible() {
    // 1. Regenerate spending non-bonus color (Blue for Krang) heals wound without drawing
    let mut state = base_playing_state(Hero::Krang);
    state.players[0].hand = vec![CardId::from(CARD_WOUND)];
    state.players[0]
        .skills
        .push(SkillId::from(SKILL_KRANG_REGENERATE));
    state.players[0].pure_mana.push(ManaToken {
        color: ManaColor::Blue,
        source: ManaTokenSource::Effect,
        cannot_power_spells: false,
    });
    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::UseSkill {
            skill_id: SkillId::from(SKILL_KRANG_REGENERATE),
        },
        epoch,
    )
    .unwrap();
    assert!(state.players[0].hand.is_empty());
    assert_undo_allowed(&state, &undo, "Regenerate without bonus draw");

    // 2. Source Opening choosing Skip (index 0) does not reroll any die
    let mut state = base_playing_state(Hero::Goldyx);
    state.players[0]
        .skills
        .push(SkillId::from(SKILL_GOLDYX_SOURCE_OPENING));
    state.source.dice = vec![SourceDie {
        id: SourceDieId::from(DIE_A_ID),
        color: ManaColor::Blue,
        is_depleted: false,
        taken_by_player_id: None,
    }];
    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::UseSkill {
            skill_id: SkillId::from(SKILL_GOLDYX_SOURCE_OPENING),
        },
        epoch,
    )
    .unwrap();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ResolveChoice { choice_index: 0 },
        epoch,
    )
    .unwrap();
    assert_undo_allowed(&state, &undo, "Source Opening skip option");

    // 3. Powered Meditation (manual discard selection, no RNG) remains reversible
    let mut state = base_playing_state(Hero::Arythea);
    state.time_of_day = TimeOfDay::Night;
    state.players[0].hand = vec![CardId::from(CARD_MEDITATION)];
    state.players[0].discard = vec![CardId::from(CARD_MARCH), CardId::from(CARD_RAGE)];
    state.players[0].pure_mana = vec![
        ManaToken {
            color: ManaColor::Green,
            source: ManaTokenSource::Effect,
            cannot_power_spells: false,
        },
        ManaToken {
            color: ManaColor::Black,
            source: ManaTokenSource::Effect,
            cannot_power_spells: false,
        },
    ];
    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardPowered {
            hand_index: 0,
            card_id: CardId::from(CARD_MEDITATION),
            mana_color: Some(BasicManaColor::Green),
        },
        epoch,
    )
    .unwrap();
    assert_undo_allowed(&state, &undo, "Powered Meditation");

    // 4. Training when AA deck is empty (no new card revealed) remains reversible
    let mut state = base_playing_state(Hero::Arythea);
    state.players[0].hand = vec![CardId::from(CARD_TRAINING), CardId::from(CARD_MARCH)];
    state.offers.advanced_actions = vec![CardId::from(CARD_REFRESHING_WALK)];
    state.decks.advanced_action_deck.clear();
    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_TRAINING),
        },
        epoch,
    )
    .unwrap();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ResolveTraining { selection_index: 0 },
        epoch,
    )
    .unwrap();
    assert_undo_allowed(&state, &undo, "Training with empty AA deck");

    // 5. Fireball powered (TakeWound + Siege Fire Attack) remains reversible per #803 criteria
    let mut state = base_playing_state(Hero::Arythea);
    state.time_of_day = TimeOfDay::Night;
    state.players[0].hand = vec![CardId::from(CARD_FIREBALL)];
    state.players[0].pure_mana = vec![
        ManaToken {
            color: ManaColor::Red,
            source: ManaTokenSource::Effect,
            cannot_power_spells: false,
        },
        ManaToken {
            color: ManaColor::Black,
            source: ManaTokenSource::Effect,
            cannot_power_spells: false,
        },
    ];
    execute_enter_combat(
        &mut state,
        0,
        &[EnemyTokenId::from(format_enemy_token_id(ENEMY_PROWLERS, 1))],
        false,
        None,
        Default::default(),
    )
    .unwrap();
    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardPowered {
            hand_index: 0,
            card_id: CardId::from(CARD_FIREBALL),
            mana_color: Some(BasicManaColor::Red),
        },
        epoch,
    )
    .unwrap();
    assert_undo_allowed(&state, &undo, "Fireball powered TakeWound");
}

#[test]
fn mana_search_autoconfirm_blocks_undo_and_rest_wound_confirm_allows_undo() {
    // 1. InitiateManaSearch -> SubsetSelect auto-confirm (selecting 2 dice) rerolls dice via RNG
    let mut state = base_playing_state(Hero::Arythea);
    state.source.dice = vec![
        SourceDie {
            id: SourceDieId::from(DIE_A_ID),
            color: ManaColor::Black,
            is_depleted: true,
            taken_by_player_id: None,
        },
        SourceDie {
            id: SourceDieId::from(DIE_B_ID),
            color: ManaColor::Gold,
            is_depleted: false,
            taken_by_player_id: None,
        },
    ];
    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::InitiateManaSearch,
        epoch,
    )
    .unwrap();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::SubsetSelect { index: 0 },
        epoch,
    )
    .unwrap();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::SubsetSelect { index: 1 },
        epoch,
    )
    .unwrap();
    assert!(!state.players[0].pending.has_active());
    assert_undo_blocked(&state, &undo, "Mana Search SubsetSelect auto-confirm");

    // 2. DeclareRest -> CompleteRest -> SubsetConfirm on RestWoundDiscard uses no RNG or hidden info
    let mut state = base_playing_state(Hero::Arythea);
    state.players[0].hand = vec![
        CardId::from(CARD_MARCH),
        CardId::from(CARD_WOUND),
        CardId::from(CARD_WOUND),
    ];
    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::DeclareRest, epoch).unwrap();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::CompleteRest {
            discard_hand_index: Some(0),
        },
        epoch,
    )
    .unwrap();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::SubsetSelect { index: 0 },
        epoch,
    )
    .unwrap();
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::SubsetConfirm, epoch).unwrap();
    assert!(!state.players[0].pending.has_active());
    assert_undo_allowed(&state, &undo, "RestWoundDiscard SubsetConfirm");
}

#[test]
fn horn_of_wrath_powered_and_remaining_edge_cases_enforce_exact_undo_boundaries() {
    // 1. Horn of Wrath powered opens a 6-option choice without rolling RNG (undo allowed);
    //    option 0 (+0) rolls 0 dice (undo allowed); option 3 (+3) rolls 3 dice (undo blocked).
    let make_horn_combat_state = || {
        let mut state = base_playing_state(Hero::Arythea);
        state.rng = mk_types::rng::RngState::new(1);
        state.players[0].hand = vec![CardId::from(CARD_HORN_OF_WRATH)];
        execute_enter_combat(
            &mut state,
            0,
            &[EnemyTokenId::from(format_enemy_token_id(ENEMY_PROWLERS, 1))],
            false,
            None,
            Default::default(),
        )
        .unwrap();
        state
    };

    let mut state = make_horn_combat_state();
    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardPowered {
            hand_index: 0,
            card_id: CardId::from(CARD_HORN_OF_WRATH),
            mana_color: None,
        },
        epoch,
    )
    .unwrap();
    assert_undo_allowed(&state, &undo, "Horn of Wrath powered PlayCardPowered choice");

    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ResolveChoice { choice_index: 0 },
        epoch,
    )
    .unwrap();
    assert_eq!(state.players[0].combat_accumulator.attack.siege, 5);
    assert_undo_allowed(&state, &undo, "Horn of Wrath powered ResolveChoice(0) no roll");

    let mut state = make_horn_combat_state();
    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardPowered {
            hand_index: 0,
            card_id: CardId::from(CARD_HORN_OF_WRATH),
            mana_color: None,
        },
        epoch,
    )
    .unwrap();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ResolveChoice { choice_index: 3 },
        epoch,
    )
    .unwrap();
    assert_eq!(state.players[0].combat_accumulator.attack.siege, 8);
    assert_undo_blocked(&state, &undo, "Horn of Wrath powered ResolveChoice(3) rolls 3 dice");

    // 2. Cure with empty deck heals wound without drawing -> remains reversible
    let mut state = base_playing_state(Hero::Arythea);
    state.players[0].deck.clear();
    state.players[0].hand = vec![CardId::from(CARD_CURE), CardId::from(CARD_WOUND)];
    state.players[0].pure_mana.push(ManaToken {
        color: ManaColor::Green,
        source: ManaTokenSource::Effect,
        cannot_power_spells: false,
    });
    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_CURE),
        },
        epoch,
    )
    .unwrap();
    assert!(state.players[0].hand.is_empty());
    assert_undo_allowed(&state, &undo, "Cure with empty deck");

    // 3. Rush of Adrenaline with 0 wounds received pushes modifier only -> remains reversible
    let mut state = base_playing_state(Hero::Arythea);
    state.players[0].hand = vec![CardId::from(CARD_RUSH_OF_ADRENALINE)];
    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_RUSH_OF_ADRENALINE),
        },
        epoch,
    )
    .unwrap();
    assert_undo_allowed(&state, &undo, "Rush of Adrenaline with 0 retroactive draws");

    // 4. Moving adjacent to an ALREADY-revealed Keep does not clear undo,
    //    whereas assaulting an unrevealed Keep at Night clears undo
    let mut state = base_playing_state(Hero::Arythea);
    state.time_of_day = TimeOfDay::Day;
    let start = HexCoord::new(0, 0);
    let step = HexCoord::new(1, 0);
    let keep_coord = HexCoord::new(2, 0);
    state.players[0].position = Some(start);
    state.players[0].move_points = 10;
    state.map.hexes.insert(
        step.key(),
        HexState {
            coord: step,
            terrain: Terrain::Plains,
            tile_id: state.map.tiles[0].tile_id,
            site: None,
            rampaging_enemies: Default::default(),
            enemies: Default::default(),
            ruins_token: None,
            shield_tokens: Vec::new(),
        },
    );
    let mut revealed_enemies = arrayvec::ArrayVec::<HexEnemy, MAX_HEX_ENEMIES>::new();
    revealed_enemies.push(HexEnemy {
        token_id: EnemyTokenId::from(format_enemy_token_id(ENEMY_CROSSBOWMEN, 1)),
        color: EnemyColor::Gray,
        is_revealed: true,
    });
    state.map.hexes.insert(
        keep_coord.key(),
        HexState {
            coord: keep_coord,
            terrain: Terrain::Plains,
            tile_id: state.map.tiles[0].tile_id,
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
            rampaging_enemies: Default::default(),
            enemies: revealed_enemies,
            ruins_token: None,
            shield_tokens: Vec::new(),
        },
    );
    let mut undo = UndoStack::new();
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let move_action = legal
        .actions
        .iter()
        .find(|a| matches!(a, LegalAction::Move { target, .. } if *target == step))
        .unwrap()
        .clone();
    apply_legal_action(&mut state, &mut undo, 0, &move_action, legal.epoch).unwrap();
    assert_undo_allowed(&state, &undo, "Move adjacent to already-revealed Keep");

    // Night assault on an unrevealed Keep reveals the garrison in combat -> blocks undo
    state.time_of_day = TimeOfDay::Night;
    state.map.hexes.get_mut(&keep_coord.key()).unwrap().enemies[0].is_revealed = false;
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let assault_action = legal
        .actions
        .iter()
        .find(|a| matches!(a, LegalAction::Move { target, .. } if *target == keep_coord))
        .unwrap()
        .clone();
    apply_legal_action(&mut state, &mut undo, 0, &assault_action, legal.epoch).unwrap();
    assert!(state.combat.is_some());
    assert_undo_blocked(&state, &undo, "Night assault on unrevealed Keep");
}

fn assert_state_restored_except_epoch(
    actual: &GameState,
    expected_before: &GameState,
    expected_epoch: u64,
    context: &str,
) {
    assert_eq!(
        actual.action_epoch, expected_epoch,
        "{context}: action_epoch must advance monotonically across Undo",
    );
    let mut actual_normalized = actual.clone();
    actual_normalized.action_epoch = expected_before.action_epoch;
    assert_eq!(
        serde_json::to_value(&actual_normalized).unwrap(),
        serde_json::to_value(expected_before).unwrap(),
        "{context}: Undo must restore exact prior GameState",
    );
}

#[test]
fn combat_declare_block_resolve_attack_and_non_summon_phases_remain_undoable() {
    let mut state = base_playing_state(Hero::Arythea);
    execute_enter_combat(
        &mut state,
        0,
        &[EnemyTokenId::from(format_enemy_token_id(ENEMY_PROWLERS, 1))],
        false,
        None,
        Default::default(),
    )
    .unwrap();

    // Abandoning an active attack declaration on EndCombatPhase(RangedSiege -> Block)
    // must still save before clearing declared targets so Undo restores the declaration.
    let enemy_iid = state.combat.as_ref().unwrap().enemies[0].instance_id.clone();
    {
        let combat = state.combat.as_mut().unwrap();
        combat.declared_attack_targets = Some(vec![enemy_iid.clone()]);
        combat.declared_attack_type = Some(CombatType::Ranged);
    }

    let mut undo = UndoStack::new();
    let before_ranged_end = state.clone();
    let epoch = state.action_epoch;

    // 1. RangedSiege -> Block (no summoners) must be reversible.
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::EndCombatPhase,
        epoch,
    )
    .unwrap();
    assert_eq!(state.combat.as_ref().unwrap().phase, CombatPhase::Block);
    assert!(state.combat.as_ref().unwrap().declared_attack_targets.is_none());
    assert!(!undo.is_checkpoint_active());
    assert_undo_allowed(&state, &undo, "EndCombatPhase(RangedSiege -> Block) without summoners");
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::Undo, epoch).unwrap();
    assert_state_restored_except_epoch(
        &state,
        &before_ranged_end,
        epoch + 1,
        "Undo EndCombatPhase(RangedSiege -> Block)",
    );

    // Advance to Block and declare a successful block -> reversible.
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::EndCombatPhase,
        epoch,
    )
    .unwrap();
    state.players[0].combat_accumulator.block = 4;
    state.players[0].combat_accumulator.block_elements.physical = 4;
    let before_block = state.clone();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::DeclareBlock {
            enemy_instance_id: enemy_iid.clone(),
            attack_index: 0,
        },
        epoch,
    )
    .unwrap();
    assert!(state.combat.as_ref().unwrap().enemies[0].is_blocked);
    assert!(!undo.is_checkpoint_active());
    assert_undo_allowed(&state, &undo, "DeclareBlock");
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::Undo, epoch).unwrap();
    assert_state_restored_except_epoch(&state, &before_block, epoch + 1, "Undo DeclareBlock");

    // Re-declare block, then Block -> AssignDamage -> Attack -> ResolveAttack must all be undoable.
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::DeclareBlock {
            enemy_instance_id: enemy_iid.clone(),
            attack_index: 0,
        },
        epoch,
    )
    .unwrap();
    let before_block_end = state.clone();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::EndCombatPhase,
        epoch,
    )
    .unwrap();
    assert_eq!(state.combat.as_ref().unwrap().phase, CombatPhase::AssignDamage);
    assert!(!undo.is_checkpoint_active());
    assert_undo_allowed(&state, &undo, "EndCombatPhase(Block -> AssignDamage)");
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::Undo, epoch).unwrap();
    assert_state_restored_except_epoch(
        &state,
        &before_block_end,
        epoch + 1,
        "Undo EndCombatPhase(Block -> AssignDamage)",
    );

    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::EndCombatPhase,
        epoch,
    )
    .unwrap();
    let before_assign_end = state.clone();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::EndCombatPhase,
        epoch,
    )
    .unwrap();
    assert_eq!(state.combat.as_ref().unwrap().phase, CombatPhase::Attack);
    assert!(!undo.is_checkpoint_active());
    assert_undo_allowed(&state, &undo, "EndCombatPhase(AssignDamage -> Attack)");
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::Undo, epoch).unwrap();
    assert_state_restored_except_epoch(
        &state,
        &before_assign_end,
        epoch + 1,
        "Undo EndCombatPhase(AssignDamage -> Attack)",
    );

    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::EndCombatPhase,
        epoch,
    )
    .unwrap();
    state.players[0].combat_accumulator.attack.normal = 3;
    state.players[0].combat_accumulator.attack.normal_elements.physical = 3;
    let combat = state.combat.as_mut().unwrap();
    combat.declared_attack_targets = Some(vec![enemy_iid]);
    combat.declared_attack_type = Some(CombatType::Melee);
    let before_resolve = state.clone();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ResolveAttack,
        epoch,
    )
    .unwrap();
    assert!(state.combat.as_ref().unwrap().enemies[0].is_defeated);
    assert!(!undo.is_checkpoint_active());
    assert_undo_allowed(&state, &undo, "ResolveAttack");
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::Undo, epoch).unwrap();
    assert_state_restored_except_epoch(&state, &before_resolve, epoch + 1, "Undo ResolveAttack");
}

#[test]
fn combat_summon_reveal_sets_checkpoint_while_non_drawing_summoners_stay_undoable() {
    // 1. Alive summoner (orc_summoners_1) draws a Brown token at RangedSiege -> Block
    //    and sets a checkpoint. Subsequent Block / AssignDamage / Attack actions remain
    //    undoable step-by-step back to post-summon Block, stopping at the summon checkpoint.
    let mut state = base_playing_state(Hero::Arythea);
    state.enemy_tokens.brown_draw = vec![EnemyTokenId::from(format_enemy_token_id(ENEMY_GARGOYLE, 1))];
    state.enemy_tokens.brown_discard.clear();
    execute_enter_combat(
        &mut state,
        0,
        &[
            EnemyTokenId::from(format_enemy_token_id(ENEMY_ORC_SUMMONERS, 1)),
            EnemyTokenId::from(format_enemy_token_id(ENEMY_PROWLERS, 1)),
        ],
        false,
        None,
        Default::default(),
    )
    .unwrap();

    let mut undo = UndoStack::new();
    undo.save(&state); // Pre-existing reversible history before summon
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndCombatPhase, epoch).unwrap();
    assert_eq!(state.combat.as_ref().unwrap().phase, CombatPhase::Block);
    assert_eq!(state.combat.as_ref().unwrap().enemies.len(), 3);
    assert!(state.combat.as_ref().unwrap().enemies[0].is_summoner_hidden);
    assert!(state.enemy_tokens.brown_draw.is_empty());
    assert!(undo.is_checkpoint_active());
    assert_undo_blocked(&state, &undo, "Summon draw at RangedSiege -> Block");

    // Post-summon reversibility: DeclareBlock -> Block->AssignDamage -> AssignDamage->Attack
    state.players[0].combat_accumulator.block = 4;
    state.players[0].combat_accumulator.block_elements.physical = 4;
    let prowlers_iid = state.combat.as_ref().unwrap().enemies[1].instance_id.clone();
    let post_summon_block = state.clone();

    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::DeclareBlock {
            enemy_instance_id: prowlers_iid,
            attack_index: 0,
        },
        epoch,
    )
    .unwrap();
    assert_undo_allowed(&state, &undo, "Post-summon DeclareBlock");
    let after_declare_block = state.clone();

    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndCombatPhase, epoch).unwrap();
    assert_eq!(state.combat.as_ref().unwrap().phase, CombatPhase::AssignDamage);
    assert_undo_allowed(&state, &undo, "Post-summon Block -> AssignDamage");
    let after_block_end = state.clone();

    // AssignDamage -> Attack removes undefeated summoned enemy, discards its token to
    // brown_discard, and unhides the summoner.
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndCombatPhase, epoch).unwrap();
    assert_eq!(state.combat.as_ref().unwrap().phase, CombatPhase::Attack);
    assert_eq!(state.combat.as_ref().unwrap().enemies.len(), 2);
    assert!(!state.combat.as_ref().unwrap().enemies[0].is_summoner_hidden);
    assert_eq!(
        state.enemy_tokens.brown_discard,
        vec![EnemyTokenId::from(format_enemy_token_id(ENEMY_GARGOYLE, 1))]
    );
    assert_undo_allowed(&state, &undo, "Post-summon AssignDamage -> Attack");

    // Step-by-step Undo back to post-summon Block, restoring summoned enemy and pile state.
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::Undo, epoch).unwrap();
    assert_state_restored_except_epoch(
        &state,
        &after_block_end,
        epoch + 1,
        "Undo post-summon AssignDamage -> Attack",
    );
    assert_eq!(state.combat.as_ref().unwrap().enemies.len(), 3);
    assert!(state.combat.as_ref().unwrap().enemies[0].is_summoner_hidden);
    assert!(state.enemy_tokens.brown_discard.is_empty());

    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::Undo, epoch).unwrap();
    assert_state_restored_except_epoch(
        &state,
        &after_declare_block,
        epoch + 1,
        "Undo post-summon Block -> AssignDamage",
    );

    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::Undo, epoch).unwrap();
    assert_state_restored_except_epoch(
        &state,
        &post_summon_block,
        epoch + 1,
        "Undo post-summon DeclareBlock",
    );
    assert!(undo.is_checkpoint_active());
    assert_undo_blocked(&state, &undo, "Stopped at summon checkpoint");

    // 2. Shrouded Necromancers (SummonGreen) drawing via discard reshuffle sets checkpoint.
    let mut state = base_playing_state(Hero::Arythea);
    state.enemy_tokens.green_draw.clear();
    state.enemy_tokens.green_discard = vec![EnemyTokenId::from(format_enemy_token_id(ENEMY_PROWLERS, 1))];
    execute_enter_combat(
        &mut state,
        0,
        &[EnemyTokenId::from(format_enemy_token_id(ENEMY_SHROUDED_NECROMANCERS, 1))],
        false,
        None,
        Default::default(),
    )
    .unwrap();
    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndCombatPhase, epoch).unwrap();
    assert_eq!(state.combat.as_ref().unwrap().enemies.len(), 2);
    assert!(undo.is_checkpoint_active());
    assert_undo_blocked(&state, &undo, "SummonGreen discard reshuffle at RangedSiege -> Block");

    // 3. Summoner defeated in RangedSiege via ResolveAttack with another enemy still alive:
    //    RangedSiege -> Block skips summoning and stays undoable back into RangedSiege and
    //    further back past ResolveAttack (when the summoner is the only enemy, #35 collapses
    //    directly to end_combat with an irreversible checkpoint).
    let mut state = base_playing_state(Hero::Arythea);
    state.enemy_tokens.brown_draw = vec![EnemyTokenId::from(format_enemy_token_id(ENEMY_GARGOYLE, 1))];
    execute_enter_combat(
        &mut state,
        0,
        &[
            EnemyTokenId::from(format_enemy_token_id(ENEMY_ORC_SUMMONERS, 1)),
            EnemyTokenId::from(format_enemy_token_id(ENEMY_GARGOYLE, 2)),
        ],
        false,
        None,
        Default::default(),
    )
    .unwrap();
    let summoner_iid = state.combat.as_ref().unwrap().enemies[0].instance_id.clone();
    state.players[0].combat_accumulator.attack.ranged = 4;
    state.players[0].combat_accumulator.attack.ranged_elements.physical = 4;
    {
        let combat = state.combat.as_mut().unwrap();
        combat.declared_attack_targets = Some(vec![summoner_iid]);
        combat.declared_attack_type = Some(CombatType::Ranged);
    }
    let before_defeat = state.clone();
    let mut undo = UndoStack::new();

    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::ResolveAttack, epoch).unwrap();
    assert!(state.combat.as_ref().unwrap().enemies[0].is_defeated);
    assert_undo_allowed(&state, &undo, "ResolveAttack defeating summoner in RangedSiege");
    let after_defeat = state.clone();

    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndCombatPhase, epoch).unwrap();
    assert_eq!(state.combat.as_ref().unwrap().phase, CombatPhase::Block);
    assert_eq!(state.combat.as_ref().unwrap().enemies.len(), 2);
    assert!(!undo.is_checkpoint_active());
    assert_undo_allowed(&state, &undo, "RangedSiege -> Block after summoner defeated");

    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::Undo, epoch).unwrap();
    assert_state_restored_except_epoch(
        &state,
        &after_defeat,
        epoch + 1,
        "Undo RangedSiege -> Block after defeated summoner",
    );
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::Undo, epoch).unwrap();
    assert_state_restored_except_epoch(
        &state,
        &before_defeat,
        epoch + 1,
        "Undo ResolveAttack defeating summoner",
    );

    // 4. Alive summoner with both draw and discard piles empty: no token drawn -> undoable.
    let mut state = base_playing_state(Hero::Arythea);
    state.enemy_tokens.brown_draw.clear();
    state.enemy_tokens.brown_discard.clear();
    execute_enter_combat(
        &mut state,
        0,
        &[EnemyTokenId::from(format_enemy_token_id(ENEMY_ORC_SUMMONERS, 1))],
        false,
        None,
        Default::default(),
    )
    .unwrap();
    let before_empty_pile_end = state.clone();
    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndCombatPhase, epoch).unwrap();
    assert_eq!(state.combat.as_ref().unwrap().phase, CombatPhase::Block);
    assert_eq!(state.combat.as_ref().unwrap().enemies.len(), 1);
    assert!(!state.combat.as_ref().unwrap().enemies[0].is_summoner_hidden);
    assert!(!undo.is_checkpoint_active());
    assert_undo_allowed(&state, &undo, "Alive summoner with exhausted draw+discard piles");
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::Undo, epoch).unwrap();
    assert_state_restored_except_epoch(
        &state,
        &before_empty_pile_end,
        epoch + 1,
        "Undo RangedSiege -> Block with exhausted summon piles",
    );
}

#[test]
fn combat_side_effectful_triggers_restore_exact_state_on_undo() {
    // 1. DeclareBlock with BurningShieldActive (Destroy) + ShieldBashArmorReduction
    let mut state = base_playing_state(Hero::Arythea);
    execute_enter_combat(
        &mut state,
        0,
        &[EnemyTokenId::from(format_enemy_token_id(ENEMY_PROWLERS, 1))],
        false,
        None,
        Default::default(),
    )
    .unwrap();
    let pid = state.players[0].id.clone();
    state.combat.as_mut().unwrap().phase = CombatPhase::Block;
    let prowlers_iid = state.combat.as_ref().unwrap().enemies[0].instance_id.clone();
    state.players[0].combat_accumulator.block = 6;
    state.players[0].combat_accumulator.block_elements.physical = 6; // Prowlers attack 4 -> excess 2
    state.active_modifiers.push(ActiveModifier {
        id: ModifierId::from(MOD_BURNING_SHIELD_ID),
        source: ModifierSource::Card {
            card_id: CardId::from(CARD_BURNING_SHIELD),
            player_id: pid.clone(),
        },
        duration: ModifierDuration::Combat,
        scope: ModifierScope::SelfScope,
        effect: ModifierEffect::BurningShieldActive {
            mode: BurningShieldMode::Destroy,
            block_value: 3,
            attack_value: 4,
        },
        created_at_round: 1,
        created_by_player_id: pid.clone(),
    });
    state.active_modifiers.push(ActiveModifier {
        id: ModifierId::from(MOD_SHIELD_BASH_ID),
        source: ModifierSource::Card {
            card_id: CardId::from(CARD_SHIELD_BASH),
            player_id: pid.clone(),
        },
        duration: ModifierDuration::Combat,
        scope: ModifierScope::SelfScope,
        effect: ModifierEffect::ShieldBashArmorReduction,
        created_at_round: 1,
        created_by_player_id: pid.clone(),
    });

    let before_block = state.clone();
    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::DeclareBlock {
            enemy_instance_id: prowlers_iid,
            attack_index: 0,
        },
        epoch,
    )
    .unwrap();
    assert!(state.combat.as_ref().unwrap().enemies[0].is_defeated);
    assert_eq!(state.players[0].fame, 2);
    assert!(!state
        .active_modifiers
        .iter()
        .any(|m| matches!(m.effect, ModifierEffect::BurningShieldActive { .. })));
    assert!(state.active_modifiers.iter().any(|m| matches!(
        m.effect,
        ModifierEffect::EnemyStat {
            stat: EnemyStat::Armor,
            amount: -2,
            ..
        }
    )));
    assert_undo_allowed(&state, &undo, "DeclareBlock with BurningShield Destroy + ShieldBash");

    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::Undo, epoch).unwrap();
    assert_state_restored_except_epoch(
        &state,
        &before_block,
        epoch + 1,
        "Undo DeclareBlock with BurningShield + ShieldBash",
    );

    // 2. ResolveAttack triggering Defend, SoulHarvesterCrystalTracking, and FamePerEnemyDefeated
    let mut state = base_playing_state(Hero::Arythea);
    execute_enter_combat(
        &mut state,
        0,
        &[
            EnemyTokenId::from(format_enemy_token_id(ENEMY_PROWLERS, 1)),
            EnemyTokenId::from(format_enemy_token_id(ENEMY_CORRUPTED_PRIESTS, 1)),
        ],
        false,
        None,
        Default::default(),
    )
    .unwrap();
    let pid = state.players[0].id.clone();
    let prowlers_iid = state.combat.as_ref().unwrap().enemies[0].instance_id.clone();
    {
        let combat = state.combat.as_mut().unwrap();
        combat.phase = CombatPhase::Attack;
        combat.declared_attack_targets = Some(vec![prowlers_iid]);
        combat.declared_attack_type = Some(CombatType::Melee);
    }
    // Prowlers armor 3 + Corrupted Priests Defend 1 = 4 required
    state.players[0].combat_accumulator.attack.normal = 4;
    state.players[0].combat_accumulator.attack.normal_elements.physical = 4;
    state.active_modifiers.push(ActiveModifier {
        id: ModifierId::from(MOD_SOUL_HARVESTER_ID),
        source: ModifierSource::Card {
            card_id: CardId::from(CARD_SOUL_HARVESTER),
            player_id: pid.clone(),
        },
        duration: ModifierDuration::Turn,
        scope: ModifierScope::SelfScope,
        effect: ModifierEffect::SoulHarvesterCrystalTracking {
            limit: 2,
            track_by_attack: false,
        },
        created_at_round: 1,
        created_by_player_id: pid.clone(),
    });
    state.active_modifiers.push(ActiveModifier {
        id: ModifierId::from(MOD_FAME_PER_ENEMY_ID),
        source: ModifierSource::Card {
            card_id: CardId::from(CARD_SWORD_OF_JUSTICE),
            player_id: pid.clone(),
        },
        duration: ModifierDuration::Turn,
        scope: ModifierScope::SelfScope,
        effect: ModifierEffect::FamePerEnemyDefeated {
            fame_per_enemy: 1,
            exclude_summoned: true,
        },
        created_at_round: 1,
        created_by_player_id: pid.clone(),
    });

    let before_attack = state.clone();
    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::ResolveAttack, epoch).unwrap();
    let combat = state.combat.as_ref().unwrap();
    assert!(combat.enemies[0].is_defeated);
    assert!(!combat.used_defend.is_empty());
    assert!(!combat.defend_bonuses.is_empty());
    assert_eq!(state.players[0].fame, 3); // 2 base + 1 FamePerEnemyDefeated
    assert_eq!(state.players[0].crystals.red, 1);
    assert!(state.active_modifiers.iter().any(|m| matches!(
        m.effect,
        ModifierEffect::SoulHarvesterCrystalTracking { limit: 1, .. }
    )));
    assert_undo_allowed(
        &state,
        &undo,
        "ResolveAttack with Defend + SoulHarvester + FamePerEnemyDefeated",
    );

    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::Undo, epoch).unwrap();
    assert_state_restored_except_epoch(
        &state,
        &before_attack,
        epoch + 1,
        "Undo ResolveAttack with Defend + SoulHarvester + FamePerEnemyDefeated",
    );

    // 3. EndCombatPhase(Block -> AssignDamage) triggering apply_auto_damage (wounds + Paralyze/KO)
    //    and DefeatIfBlocked
    let mut state = base_playing_state(Hero::Arythea);
    state.players[0].armor = 2; // Two unblocked Medusas (6 each) deal 3 + 3 = 6 wounds >= printed hand limit 5 -> KO + Paralyze
    state.players[0].hand = vec![CardId::from(CARD_MARCH), CardId::from(CARD_RAGE)];
    state.players[0].combat_accumulator.block = 2;
    state.players[0].combat_accumulator.block_elements.physical = 2;
    execute_enter_combat(
        &mut state,
        0,
        &[
            EnemyTokenId::from(format_enemy_token_id(ENEMY_PROWLERS, 1)),
            EnemyTokenId::from(format_enemy_token_id(ENEMY_MEDUSA, 1)),
            EnemyTokenId::from(format_enemy_token_id(ENEMY_MEDUSA, 2)),
        ],
        false,
        None,
        Default::default(),
    )
    .unwrap();
    let pid = state.players[0].id.clone();
    let prowlers_iid = state.combat.as_ref().unwrap().enemies[0].instance_id.clone();
    {
        let combat = state.combat.as_mut().unwrap();
        combat.phase = CombatPhase::Block;
        combat.enemies[0].attacks_blocked[0] = true;
        combat.enemies[0].is_blocked = true;
    }
    state.active_modifiers.push(ActiveModifier {
        id: ModifierId::from(MOD_DEFEAT_IF_BLOCKED_ID),
        source: ModifierSource::Card {
            card_id: CardId::from(CARD_CHILL),
            player_id: pid.clone(),
        },
        duration: ModifierDuration::Combat,
        scope: ModifierScope::OneEnemy {
            enemy_id: prowlers_iid.as_str().to_string(),
        },
        effect: ModifierEffect::DefeatIfBlocked,
        created_at_round: 1,
        created_by_player_id: pid.clone(),
    });

    let before_block_end = state.clone();
    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndCombatPhase, epoch).unwrap();
    assert_eq!(state.combat.as_ref().unwrap().phase, CombatPhase::AssignDamage);
    assert!(state.combat.as_ref().unwrap().enemies[0].is_defeated);
    assert_eq!(state.players[0].fame, 2);
    assert!(state.players[0].flags.contains(PlayerFlags::KNOCKED_OUT));
    assert_eq!(
        state.players[0]
            .hand
            .iter()
            .filter(|c| c.as_str() == CARD_WOUND)
            .count(),
        6
    );
    assert_eq!(state.players[0].discard.len(), 2);
    assert_eq!(state.players[0].combat_accumulator.block, 0);
    assert_undo_allowed(&state, &undo, "EndCombatPhase(Block -> AssignDamage) auto-damage + DefeatIfBlocked");

    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::Undo, epoch).unwrap();
    assert_state_restored_except_epoch(
        &state,
        &before_block_end,
        epoch + 1,
        "Undo EndCombatPhase(Block -> AssignDamage) auto-damage + DefeatIfBlocked",
    );

    // 3b. EndCombatPhase(Block -> AssignDamage) auto-assigned Paralyze WITHOUT Knockout:
    //     one Medusa (6 dmg) vs armor 3 -> 2 wounds (< printed hand limit 5, no KO),
    //     so non-wound hand discard is strictly from apply_auto_damage's Paralyze cleanup.
    let mut state = base_playing_state(Hero::Arythea);
    state.players[0].armor = 3;
    state.players[0].hand = vec![CardId::from(CARD_MARCH), CardId::from(CARD_RAGE)];
    execute_enter_combat(
        &mut state,
        0,
        &[EnemyTokenId::from(format_enemy_token_id(ENEMY_MEDUSA, 1))],
        false,
        None,
        Default::default(),
    )
    .unwrap();
    state.combat.as_mut().unwrap().phase = CombatPhase::Block;

    let before_paralyze_auto = state.clone();
    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndCombatPhase, epoch).unwrap();
    assert_eq!(state.combat.as_ref().unwrap().phase, CombatPhase::AssignDamage);
    assert!(!state.players[0].flags.contains(PlayerFlags::KNOCKED_OUT));
    assert!(!state.combat.as_ref().unwrap().has_paralyze_damage_to_hero);
    assert_eq!(
        state.players[0].hand,
        vec![CardId::from(CARD_WOUND), CardId::from(CARD_WOUND)]
    );
    assert_eq!(
        state.players[0].discard,
        vec![CardId::from(CARD_MARCH), CardId::from(CARD_RAGE)]
    );
    assert_undo_allowed(
        &state,
        &undo,
        "EndCombatPhase(Block -> AssignDamage) auto-assigned Paralyze without Knockout",
    );

    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::Undo, epoch).unwrap();
    assert_state_restored_except_epoch(
        &state,
        &before_paralyze_auto,
        epoch + 1,
        "Undo EndCombatPhase(Block -> AssignDamage) auto-assigned Paralyze without Knockout",
    );

    // 4. EndCombatPhase(AssignDamage -> Attack) triggering Paralyze hand discard + Dueling bonus
    let mut state = base_playing_state(Hero::Wolfhawk);
    state.players[0].armor = 3; // Medusa 6 dmg -> 2 wounds (< hand_limit 5, so Paralyze discards on AssignDamage -> Attack)
    state.players[0].hand_limit = 5;
    state.players[0].hand = vec![CardId::from(CARD_MARCH), CardId::from(CARD_RAGE)];
    state.players[0].units.push(PlayerUnit {
        instance_id: UnitInstanceId::from(PEASANTS_INSTANCE_ID),
        unit_id: UnitId::from(UNIT_PEASANTS),
        level: 1,
        state: UnitState::Ready,
        wounded: false,
        poisoned: false,
        used_resistance_this_combat: false,
        used_ability_indices: Vec::new(),
        mana_token: None,
    });
    execute_enter_combat(
        &mut state,
        0,
        &[EnemyTokenId::from(format_enemy_token_id(ENEMY_MEDUSA, 1))],
        false,
        None,
        Default::default(),
    )
    .unwrap();
    let pid = state.players[0].id.clone();
    let medusa_iid = state.combat.as_ref().unwrap().enemies[0].instance_id.clone();
    state.combat.as_mut().unwrap().phase = CombatPhase::AssignDamage;
    state.active_modifiers.push(ActiveModifier {
        id: ModifierId::from(MOD_DUELING_TARGET_ID),
        source: ModifierSource::Skill {
            skill_id: SkillId::from(SKILL_WOLFHAWK_DUELING),
            player_id: pid.clone(),
        },
        duration: ModifierDuration::Combat,
        scope: ModifierScope::SelfScope,
        effect: ModifierEffect::DuelingTarget {
            enemy_instance_id: medusa_iid.as_str().to_string(),
            attack_applied: false,
            unit_involved: false,
        },
        created_at_round: 1,
        created_by_player_id: pid,
    });

    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::AssignDamageToHero {
            enemy_index: 0,
            attack_index: 0,
        },
        epoch,
    )
    .unwrap();
    assert!(state.combat.as_ref().unwrap().has_paralyze_damage_to_hero);
    assert!(!state.players[0].flags.contains(PlayerFlags::KNOCKED_OUT));
    // Per official FAQ (#1643), Paralyze hand wounds immediately discard non-wounds.
    assert!(state
        .players[0]
        .hand
        .iter()
        .all(|c| c.as_str() == CARD_WOUND));
    assert_eq!(state.players[0].discard.len(), 2);

    let before_assign_end = state.clone();
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndCombatPhase, epoch).unwrap();
    assert_eq!(state.combat.as_ref().unwrap().phase, CombatPhase::Attack);
    assert!(state
        .players[0]
        .hand
        .iter()
        .all(|c| c.as_str() == CARD_WOUND));
    assert_eq!(state.players[0].discard.len(), 2);
    assert!(state
        .combat
        .as_ref()
        .unwrap()
        .per_enemy_attack
        .contains_key(medusa_iid.as_str()));
    assert!(state.active_modifiers.iter().any(|m| matches!(
        m.effect,
        ModifierEffect::DuelingTarget {
            attack_applied: true,
            ..
        }
    )));
    assert_undo_allowed(
        &state,
        &undo,
        "EndCombatPhase(AssignDamage -> Attack) with Paralyze discard + Dueling",
    );

    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::Undo, epoch).unwrap();
    assert_state_restored_except_epoch(
        &state,
        &before_assign_end,
        epoch + 1,
        "Undo EndCombatPhase(AssignDamage -> Attack) with Paralyze + Dueling",
    );
}

#[test]
fn combat_rejected_actions_and_cooperative_cross_player_undo_boundary() {
    // 1. Rejected calls outside combat leave an existing UndoStack untouched.
    let mut state = base_playing_state(Hero::Arythea);
    let mut undo = UndoStack::new();
    undo.save(&state);
    let before = state.clone();
    let epoch = state.action_epoch;

    assert!(apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::DeclareBlock {
            enemy_instance_id: CombatInstanceId::from(MISSING_ENEMY_ID),
            attack_index: 0,
        },
        epoch,
    )
    .is_err());
    assert!(apply_legal_action(&mut state, &mut undo, 0, &LegalAction::ResolveAttack, epoch).is_err());
    assert!(apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndCombatPhase, epoch).is_err());
    assert_eq!(undo.depth(), 1);
    assert!(!undo.is_checkpoint_active());
    assert_state_restored_except_epoch(&state, &before, epoch, "Rejected combat actions outside combat");

    // 2. Rejected DeclareBlock (unknown enemy / attack_count(def) bound / missing attacks_blocked
    //    slot / already-blocked attack) and rejected ResolveAttack (no declaration / invalid
    //    target) inside combat leave UndoStack untouched.
    execute_enter_combat(
        &mut state,
        0,
        &[EnemyTokenId::from(format_enemy_token_id(ENEMY_PROWLERS, 1))],
        false,
        None,
        Default::default(),
    )
    .unwrap();
    state.combat.as_mut().unwrap().phase = CombatPhase::Block;
    let prowlers_iid = state.combat.as_ref().unwrap().enemies[0].instance_id.clone();
    let mut undo = UndoStack::new();
    undo.save(&state);
    let before = state.clone();
    let epoch = state.action_epoch;

    assert!(apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::DeclareBlock {
            enemy_instance_id: CombatInstanceId::from(MISSING_ENEMY_ID),
            attack_index: 0,
        },
        epoch,
    )
    .is_err());
    // Out-of-range index against enemy definition's attack_count(def) bound.
    assert!(apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::DeclareBlock {
            enemy_instance_id: prowlers_iid.clone(),
            attack_index: 99,
        },
        epoch,
    )
    .is_err());
    assert!(apply_legal_action(&mut state, &mut undo, 0, &LegalAction::ResolveAttack, epoch).is_err());
    assert_eq!(undo.depth(), 1);
    assert!(!undo.is_checkpoint_active());
    assert_state_restored_except_epoch(
        &state,
        &before,
        epoch,
        "Rejected DeclareBlock/ResolveAttack before attack declaration",
    );

    // Defined attack (index 0 < attack_count(def)) with truncated attacks_blocked storage and
    // sufficient block: tests the pre-save attacks_blocked.len() bound directly (without it,
    // undo_stack.save would push a snapshot before attacks_blocked.get_mut(0) returned Err).
    state.players[0].combat_accumulator.block = 4;
    state.players[0].combat_accumulator.block_elements.physical = 4;
    state.combat.as_mut().unwrap().enemies[0].attacks_blocked.clear();
    let before_missing_slot = state.clone();
    assert!(apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::DeclareBlock {
            enemy_instance_id: prowlers_iid.clone(),
            attack_index: 0,
        },
        epoch,
    )
    .is_err());
    assert_eq!(undo.depth(), 1);
    assert!(!undo.is_checkpoint_active());
    assert_state_restored_except_epoch(
        &state,
        &before_missing_slot,
        epoch,
        "Rejected DeclareBlock with missing attacks_blocked slot",
    );

    // Already-blocked attack is ineligible for DeclareBlock and must not mutate undo_stack.
    state.combat.as_mut().unwrap().enemies[0].attacks_blocked = vec![true];
    let before_already_blocked = state.clone();
    assert!(apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::DeclareBlock {
            enemy_instance_id: prowlers_iid,
            attack_index: 0,
        },
        epoch,
    )
    .is_err());
    assert_eq!(undo.depth(), 1);
    assert!(!undo.is_checkpoint_active());
    assert_state_restored_except_epoch(
        &state,
        &before_already_blocked,
        epoch,
        "Rejected DeclareBlock on already-blocked attack",
    );

    {
        let combat = state.combat.as_mut().unwrap();
        combat.phase = CombatPhase::Attack;
        combat.declared_attack_targets = Some(vec![CombatInstanceId::from(MISSING_ENEMY_ID)]);
        combat.declared_attack_type = Some(CombatType::Melee);
    }
    let before_bad_target = state.clone();
    assert!(apply_legal_action(&mut state, &mut undo, 0, &LegalAction::ResolveAttack, epoch).is_err());
    assert_eq!(undo.depth(), 1);
    assert!(!undo.is_checkpoint_active());
    assert_state_restored_except_epoch(
        &state,
        &before_bad_target,
        epoch,
        "Rejected ResolveAttack with invalid target",
    );

    // 3. Cooperative assault: rejected EndCombatPhase with unresolved invitee damage leaves
    //    undo intact; invitee damage sets cross-player checkpoint; active player's subsequent
    //    EndCombatPhase(AssignDamage -> Attack) is undoable back to post-invitee state only.
    let mut state = create_two_player_game(42, Hero::Arythea, Hero::Tovak);
    state.round_phase = RoundPhase::PlayerTurns;
    state.current_player_index = 0;
    let mut assignments = std::collections::BTreeMap::new();
    assignments.insert(
        state.players[0].id.as_str().to_string(),
        vec![COOP_ENEMY_0_ID.to_string()],
    );
    assignments.insert(
        state.players[1].id.as_str().to_string(),
        vec![COOP_ENEMY_1_ID.to_string()],
    );
    state.combat = Some(Box::new(CombatState {
        phase: CombatPhase::AssignDamage,
        combat_context: CombatContext::CooperativeAssault,
        enemies: vec![
            build_combat_enemy(
                CombatInstanceId::from(COOP_ENEMY_0_ID),
                EnemyId::from(ENEMY_PROWLERS),
                1,
                true,
                None,
                CombatEnemyOrigin::default(),
            ),
            build_combat_enemy(
                CombatInstanceId::from(COOP_ENEMY_1_ID),
                EnemyId::from(ENEMY_PROWLERS),
                1,
                true,
                None,
                CombatEnemyOrigin::default(),
            ),
        ],
        enemy_assignments: Some(assignments),
        cooperative_participants: vec![state.players[0].id.clone(), state.players[1].id.clone()],
        active_cooperative_participant_idx: Some(0),
        ..CombatState::default()
    }));

    let mut undo = UndoStack::new();
    // Active player attempting EndCombatPhase while their own enemy_0 still has unassigned damage fails
    // without mutating undo_stack.
    let before_rejected_end = state.clone();
    let epoch = state.action_epoch;
    assert!(apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndCombatPhase, epoch).is_err());
    assert_eq!(undo.depth(), 0);
    assert!(!undo.is_checkpoint_active());
    assert_state_restored_except_epoch(
        &state,
        &before_rejected_end,
        epoch,
        "Rejected EndCombatPhase during unresolved damage",
    );

    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::AssignDamageToHero {
            enemy_index: 0,
            attack_index: 0,
        },
        epoch,
    )
    .unwrap();
    assert_eq!(undo.depth(), 1);
    assert!(!undo.is_checkpoint_active());

    // While player 0 owns AssignDamage, player 1 has no enumerated legal actions.
    assert!(
        mk_engine::legal_actions::enumerate_legal_actions_with_undo(&state, 1, &undo)
            .actions
            .is_empty(),
        "Non-active player 1 must have no legal actions during player 0's AssignDamage"
    );

    // Unit-level UndoPolicy check: invoking apply_legal_action directly for non-active
    // player 1 promotes to Checkpoint and blocks undoing past the cross-player mutation.
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        1,
        &LegalAction::AssignDamageToHero {
            enemy_index: 1,
            attack_index: 0,
        },
        epoch,
    )
    .unwrap();
    assert!(undo.is_checkpoint_active());
    assert_undo_blocked(&state, &undo, "After invitee cooperative damage assignment");
    let post_invitee_state = state.clone();

    // Active player advances AssignDamage -> Attack -> undoable back to post-invitee state.
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndCombatPhase, epoch).unwrap();
    assert_eq!(state.combat.as_ref().unwrap().phase, CombatPhase::Attack);
    assert_eq!(undo.depth(), 1);
    assert_undo_allowed(&state, &undo, "Coop EndCombatPhase(AssignDamage -> Attack)");

    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::Undo, epoch).unwrap();
    assert_state_restored_except_epoch(
        &state,
        &post_invitee_state,
        epoch + 1,
        "Undo coop EndCombatPhase(AssignDamage -> Attack)",
    );
    assert!(undo.is_checkpoint_active());
    assert_undo_blocked(&state, &undo, "Cannot undo back past invitee action");
}

#[test]
fn combat_completion_sets_checkpoint_on_victory_and_retreat() {
    // 1. Victory conquering an already-revealed Keep sets checkpoint on EndCombatPhase(Attack).
    let mut state = base_playing_state(Hero::Arythea);
    state.time_of_day = TimeOfDay::Day;
    let start = HexCoord::new(0, 0);
    let keep_coord = HexCoord::new(1, 0);
    state.players[0].position = Some(start);
    state.players[0].move_points = 10;
    let mut keep_enemies = arrayvec::ArrayVec::<HexEnemy, MAX_HEX_ENEMIES>::new();
    keep_enemies.push(HexEnemy {
        token_id: EnemyTokenId::from(format_enemy_token_id(ENEMY_CROSSBOWMEN, 1)),
        color: EnemyColor::Gray,
        is_revealed: true,
    });
    state.map.hexes.insert(
        keep_coord.key(),
        HexState {
            coord: keep_coord,
            terrain: Terrain::Plains,
            tile_id: state.map.tiles[0].tile_id,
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
            rampaging_enemies: Default::default(),
            enemies: keep_enemies,
            ruins_token: None,
            shield_tokens: Vec::new(),
        },
    );

    let mut undo = UndoStack::new();
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let assault_action = legal
        .actions
        .iter()
        .find(|a| matches!(a, LegalAction::Move { target, .. } if *target == keep_coord))
        .unwrap()
        .clone();
    apply_legal_action(&mut state, &mut undo, 0, &assault_action, legal.epoch).unwrap();
    assert!(state.combat.is_some());
    assert_undo_allowed(&state, &undo, "Assaulting already-revealed Keep");

    // Advance RangedSiege -> Block -> AssignDamage -> Attack, defeat Crossbowmen (armor 4).
    for _ in 0..3 {
        let epoch = state.action_epoch;
        apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndCombatPhase, epoch).unwrap();
    }
    assert_eq!(state.combat.as_ref().unwrap().phase, CombatPhase::Attack);
    let garrison_iid = state.combat.as_ref().unwrap().enemies[0].instance_id.clone();
    state.players[0].combat_accumulator.attack.normal = 4;
    state.players[0].combat_accumulator.attack.normal_elements.physical = 4;
    {
        let combat = state.combat.as_mut().unwrap();
        combat.declared_attack_targets = Some(vec![garrison_iid]);
        combat.declared_attack_type = Some(CombatType::Melee);
    }
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::ResolveAttack, epoch).unwrap();
    assert!(state.combat.as_ref().unwrap().enemies[0].is_defeated);
    assert_undo_allowed(&state, &undo, "Before EndCombatPhase(Attack) on Keep victory");

    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndCombatPhase, epoch).unwrap();
    assert!(state.combat.is_none());
    assert!(state.map.hexes[&keep_coord.key()].site.as_ref().unwrap().is_conquered);
    assert!(undo.is_checkpoint_active());
    assert_undo_blocked(&state, &undo, "EndCombatPhase(Attack) victory conquering Keep");

    // 2. Retreating with zero enemies defeated and no site/rewards also sets checkpoint.
    let mut state = base_playing_state(Hero::Arythea);
    execute_enter_combat(
        &mut state,
        0,
        &[EnemyTokenId::from(format_enemy_token_id(ENEMY_PROWLERS, 1))],
        false,
        None,
        Default::default(),
    )
    .unwrap();
    let mut undo = UndoStack::new();
    for _ in 0..3 {
        let epoch = state.action_epoch;
        apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndCombatPhase, epoch).unwrap();
    }
    assert_eq!(state.combat.as_ref().unwrap().phase, CombatPhase::Attack);
    assert_eq!(undo.depth(), 3);
    assert_undo_allowed(&state, &undo, "Before EndCombatPhase(Attack) on retreat");

    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndCombatPhase, epoch).unwrap();
    assert!(state.combat.is_none());
    assert_eq!(state.players[0].fame, 0);
    assert!(undo.is_checkpoint_active());
    assert_undo_blocked(&state, &undo, "EndCombatPhase(Attack) retreat with 0 defeats");
}

fn push_rush_active(
    state: &mut mk_types::state::GameState,
    player_idx: usize,
    remaining_draws: u32,
) {
    let pid = state.players[player_idx].id.clone();
    mk_engine::modifiers::push_modifier(
        state,
        player_idx,
        CARD_RUSH_OF_ADRENALINE,
        ModifierSource::Card {
            card_id: CardId::from(CARD_RUSH_OF_ADRENALINE),
            player_id: pid,
        },
        ModifierDuration::Turn,
        ModifierScope::SelfScope,
        ModifierEffect::RushOfAdrenalineActive {
            mode: mk_types::modifier::RushOfAdrenalineMode::Basic,
            remaining_draws,
            thrown_first_wound: false,
        },
    );
}

fn remaining_rush_draws(state: &mk_types::state::GameState) -> u32 {
    state
        .active_modifiers
        .iter()
        .find_map(|m| match &m.effect {
            ModifierEffect::RushOfAdrenalineActive {
                remaining_draws, ..
            } => Some(*remaining_draws),
            _ => None,
        })
        .unwrap_or(0)
}

#[test]
fn rush_deferred_undo_boundaries_nonempty_blocks_and_empty_allows() {
    use mk_types::enums::{PvpCombatPhase, PvpDefenderAttendance, PvpSubPhase};
    use mk_types::state::{PvpCombatState, PvpPendingAttack};

    for has_deck in [true, false] {
        let deck = if has_deck {
            vec![CardId::from(CARD_MARCH), CardId::from(CARD_RAGE)]
        } else {
            vec![]
        };
        let label = if has_deck { "non-empty deck" } else { "empty deck" };

        // 1. AssignDamageToHero
        let mut state = base_playing_state(Hero::Arythea);
        state.players[0].armor = 4; // Prowlers (4 dmg) -> 1 wound
        state.players[0].deck = deck.clone();
        push_rush_active(&mut state, 0, 3);
        execute_enter_combat(
            &mut state,
            0,
            &[EnemyTokenId::from(format_enemy_token_id(ENEMY_PROWLERS, 1))],
            false,
            None,
            Default::default(),
        )
        .unwrap();
        state.combat.as_mut().unwrap().phase = CombatPhase::AssignDamage;
        let mut undo = UndoStack::new();
        let epoch = state.action_epoch;
        apply_legal_action(
            &mut state,
            &mut undo,
            0,
            &LegalAction::AssignDamageToHero {
                enemy_index: 0,
                attack_index: 0,
            },
            epoch,
        )
        .unwrap();
        assert_eq!(remaining_rush_draws(&state), 2);
        if has_deck {
            assert_undo_blocked(&state, &undo, &format!("AssignDamageToHero ({label})"));
        } else {
            assert_undo_allowed(&state, &undo, &format!("AssignDamageToHero ({label})"));
        }

        // 2. EndCombatPhase (auto-damage)
        let mut state = base_playing_state(Hero::Arythea);
        state.players[0].armor = 4;
        state.players[0].deck = deck.clone();
        push_rush_active(&mut state, 0, 3);
        execute_enter_combat(
            &mut state,
            0,
            &[EnemyTokenId::from(format_enemy_token_id(ENEMY_PROWLERS, 1))],
            false,
            None,
            Default::default(),
        )
        .unwrap();
        state.combat.as_mut().unwrap().phase = CombatPhase::Block;
        let mut undo = UndoStack::new();
        let epoch = state.action_epoch;
        apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndCombatPhase, epoch).unwrap();
        assert_eq!(remaining_rush_draws(&state), 2);
        if has_deck {
            assert_undo_blocked(&state, &undo, &format!("EndCombatPhase auto-damage ({label})"));
        } else {
            assert_undo_allowed(&state, &undo, &format!("EndCombatPhase auto-damage ({label})"));
        }

        // 3. AssignPvpDamageToHero (no KO)
        let mut state = create_two_player_game(1, Hero::Arythea, Hero::Tovak);
        place_initial_tiles(&mut state);
        state.round_phase = RoundPhase::PlayerTurns;
        state.current_player_index = 0;
        for p in &mut state.players {
            p.pending = Default::default();
        }
        state.players[1].armor = 3;
        state.players[1].hand_limit = 5;
        state.players[1].deck = deck.clone();
        push_rush_active(&mut state, 1, 3);
        let p0_id = state.players[0].id.clone();
        let p1_id = state.players[1].id.clone();
        state.pvp_combat = Some(Box::new(PvpCombatState {
            aggressor_id: p0_id.clone(),
            aggressor_idx: 0,
            defender_id: p1_id,
            defender_idx: 1,
            combat_hex_coord: HexCoord::new(0, 0),
            aggressor_origin: None,
            is_at_fortified_site: false,
            phase: PvpCombatPhase::Melee,
            sub_phase: PvpSubPhase::AssignDamage,
            current_attacker_id: Some(p0_id),
            defender_attendance: Some(PvpDefenderAttendance::Full),
            consecutive_passes: 0,
            pre_attendance_plunder_checked: false,
            pending_attack: Some(PvpPendingAttack {
                elements: Default::default(),
                total_attack: 3,
                remaining_damage: 3,
                block_applied: 0,
                is_melee: true,
                attacking_unit_ids: Vec::new(),
                contributions: Vec::new(),
                hero_contributed: true,
                taunt_redirect_unit_id: None,
                mana_spent: 0,
            }),
            swiftness_removed: false,
            current_attack_unit_ids: Vec::new(),
            current_attack_unit_pools: Default::default(),
            current_block_unit_ids: Vec::new(),
            current_attack_mana_spent: 0,
            last_block_reduced_to_zero_by: None,
            blocked_units_by_player: Default::default(),
            blocked_enemy_counts_by_player: Default::default(),
            possessed_attacks: Default::default(),
            deferred_melee_attacks: Default::default(),
            wounds_to_hand_by_player: Default::default(),
            non_enemy_wounds_to_hand_pre_attack: Default::default(),
        }));
        let mut undo = UndoStack::new();
        let epoch = state.action_epoch;
        apply_legal_action(
            &mut state,
            &mut undo,
            0,
            &LegalAction::AssignPvpDamageToHero,
            epoch,
        )
        .unwrap();
        assert_eq!(remaining_rush_draws(&state), 2);
        if has_deck {
            assert_undo_blocked(&state, &undo, &format!("AssignPvpDamageToHero ({label})"));
        } else {
            assert_undo_allowed(&state, &undo, &format!("AssignPvpDamageToHero ({label})"));
        }

        // 4. PlayCardBasic(Blood Rage -> wound option -> TakeWound)
        let mut state = base_playing_state(Hero::Arythea);
        state.players[0].hand = vec![CardId::from(CARD_BLOOD_RAGE)];
        state.players[0].deck = deck.clone();
        push_rush_active(&mut state, 0, 3);
        execute_enter_combat(
            &mut state,
            0,
            &[EnemyTokenId::from(format_enemy_token_id(ENEMY_PROWLERS, 1))],
            false,
            None,
            Default::default(),
        )
        .unwrap();
        state.combat.as_mut().unwrap().phase = CombatPhase::Attack;
        let mut undo = UndoStack::new();
        let epoch = state.action_epoch;
        apply_legal_action(
            &mut state,
            &mut undo,
            0,
            &LegalAction::PlayCardBasic {
                hand_index: 0,
                card_id: CardId::from(CARD_BLOOD_RAGE),
            },
            epoch,
        )
        .unwrap();
        let epoch = state.action_epoch;
        apply_legal_action(
            &mut state,
            &mut undo,
            0,
            &LegalAction::ResolveChoice { choice_index: 1 },
            epoch,
        )
        .unwrap();
        assert_eq!(remaining_rush_draws(&state), 2);
        if has_deck {
            assert_undo_blocked(&state, &undo, &format!("Blood Rage TakeWound ({label})"));
        } else {
            assert_undo_allowed(&state, &undo, &format!("Blood Rage TakeWound ({label})"));
        }

        // 5. PlayCardBasic(Blood of Ancients)
        let mut state = base_playing_state(Hero::Arythea);
        state.players[0].hand = vec![CardId::from(CARD_BLOOD_OF_ANCIENTS)];
        state.players[0].deck = deck.clone();
        state.offers.advanced_actions.clear();
        push_rush_active(&mut state, 0, 3);
        let mut undo = UndoStack::new();
        let epoch = state.action_epoch;
        apply_legal_action(
            &mut state,
            &mut undo,
            0,
            &LegalAction::PlayCardBasic {
                hand_index: 0,
                card_id: CardId::from(CARD_BLOOD_OF_ANCIENTS),
            },
            epoch,
        )
        .unwrap();
        assert_eq!(remaining_rush_draws(&state), 2);
        if has_deck {
            assert_undo_blocked(&state, &undo, &format!("Blood of Ancients ({label})"));
        } else {
            assert_undo_allowed(&state, &undo, &format!("Blood of Ancients ({label})"));
        }

        // 6. PlayCardPowered(Mana Meltdown -> Mana Radiance)
        let mut state = base_playing_state(Hero::Arythea);
        state.players[0].hand = vec![CardId::from(CARD_MANA_MELTDOWN)];
        state.players[0].crystals.red = 1;
        state.players[0].pure_mana.push(ManaToken {
            color: ManaColor::Red,
            source: ManaTokenSource::Effect,
            cannot_power_spells: false,
        });
        state.players[0].pure_mana.push(ManaToken {
            color: ManaColor::Black,
            source: ManaTokenSource::Effect,
            cannot_power_spells: false,
        });
        state.time_of_day = TimeOfDay::Night;
        state.players[0].deck = deck;
        push_rush_active(&mut state, 0, 3);
        let mut undo = UndoStack::new();
        let epoch = state.action_epoch;
        apply_legal_action(
            &mut state,
            &mut undo,
            0,
            &LegalAction::PlayCardPowered {
                hand_index: 0,
                card_id: CardId::from(CARD_MANA_MELTDOWN),
                mana_color: Some(BasicManaColor::Red),
            },
            epoch,
        )
        .unwrap();
        // Resolve ManaSourceSelect (pay Red token + Black token, keeping Red crystal),
        // then ManaMeltdownColorSelect (Red, index 0) to take 1 wound and trigger Rush draw.
        if matches!(
            state.players[0].pending.active,
            Some(mk_types::pending::ActivePending::Choice(ref c))
                if matches!(c.resolution, mk_types::pending::ChoiceResolution::ManaSourceSelect { .. })
        ) {
            let pay_epoch = state.action_epoch;
            apply_legal_action(
                &mut state,
                &mut undo,
                0,
                &LegalAction::ResolveChoice { choice_index: 0 },
                pay_epoch,
            )
            .unwrap();
        }
        assert!(matches!(
            state.players[0].pending.active,
            Some(mk_types::pending::ActivePending::Choice(ref c))
                if matches!(c.resolution, mk_types::pending::ChoiceResolution::ManaMeltdownColorSelect { .. })
        ));
        let choice_epoch = state.action_epoch;
        apply_legal_action(
            &mut state,
            &mut undo,
            0,
            &LegalAction::ResolveChoice { choice_index: 0 },
            choice_epoch,
        )
        .unwrap();
        assert_eq!(remaining_rush_draws(&state), 2);
        if has_deck {
            assert_undo_blocked(&state, &undo, &format!("Mana Meltdown powered ({label})"));
        } else {
            assert_undo_allowed(&state, &undo, &format!("Mana Meltdown powered ({label})"));
        }
    }
}
