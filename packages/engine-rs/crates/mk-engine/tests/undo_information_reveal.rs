//! Undo checkpoint tests for hidden-information reveals and RNG outcomes (#803).

use mk_engine::{
    action_pipeline::apply_legal_action,
    combat::execute_enter_combat,
    effect_queue::WOUND_CARD_ID,
    legal_actions::enumerate_legal_actions_with_undo,
    setup::{create_solo_game, place_initial_tiles},
    undo::UndoStack,
};
use mk_types::{
    enums::{
        BasicManaColor, EnemyColor, Hero, ManaColor, RoundPhase, SiteType, Terrain, TimeOfDay,
        UnitState,
    },
    hex::HexCoord,
    ids::{CardId, EnemyTokenId, RuinsTokenId, SkillId, SourceDieId, UnitId, UnitInstanceId},
    legal_action::LegalAction,
    state::{
        GameState, HexEnemy, HexState, ManaToken, ManaTokenSource, PlayerUnit, RuinsToken, Site,
        SourceDie, MAX_HEX_ENEMIES,
    },
};

const MARCH_ID: &str = "march";
const RAGE_ID: &str = "rage";
const SWIFTNESS_ID: &str = "swiftness";
const TRANQUILITY_ID: &str = "tranquility";
const FIREBALL_ID: &str = "fireball";
const CURE_ID: &str = "cure";
const RUSH_OF_ADRENALINE_ID: &str = "rush_of_adrenaline";
const TRAINING_ID: &str = "training";
const BOOK_OF_WISDOM_ID: &str = "book_of_wisdom";
const MYSTERIOUS_BOX_ID: &str = "mysterious_box";
const RUBY_RING_ID: &str = "ruby_ring";
const ENDLESS_GEM_POUCH_ID: &str = "endless_gem_pouch";
const HORN_OF_WRATH_ID: &str = "horn_of_wrath";
const MANA_STORM_ID: &str = "mana_storm";
const MEDITATION_ID: &str = "meditation";
const CALL_TO_ARMS_ID: &str = "call_to_arms";
const BLOOD_RAGE_ID: &str = "blood_rage";
const REFRESHING_WALK_ID: &str = "refreshing_walk";
const TOVAK_MOTIVATION_ID: &str = "tovak_motivation";
const TOVAK_I_FEEL_NO_PAIN_ID: &str = "tovak_i_feel_no_pain";
const KRANG_REGENERATE_ID: &str = "krang_regenerate";
const GOLDYX_SOURCE_OPENING_ID: &str = "goldyx_source_opening";
const SCOUTS_UNIT_ID: &str = "scouts";
const SCOUTS_INSTANCE_ID: &str = "unit_0";
const PEASANTS_UNIT_ID: &str = "peasants";
const FORESTERS_UNIT_ID: &str = "foresters";
const PROWLERS_TOKEN_ID: &str = "prowlers_1";
const CROSSBOWMEN_TOKEN_ID: &str = "crossbowmen_1";
const ALTAR_BLUE_RUINS_ID: &str = "altar_blue";
const DIE_A_ID: &str = "die_a";
const DIE_B_ID: &str = "die_b";

fn base_playing_state(hero: Hero) -> GameState {
    let mut state = create_solo_game(42, hero);
    state.round_phase = RoundPhase::PlayerTurns;
    state.source.dice.clear();
    state.players[0].deck = vec![CardId::from(RAGE_ID), CardId::from(SWIFTNESS_ID)];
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
    state.players[0].hand = vec![CardId::from(MARCH_ID)];
    state.players[0]
        .skills
        .push(SkillId::from(TOVAK_MOTIVATION_ID));
    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::UseSkill {
            skill_id: SkillId::from(TOVAK_MOTIVATION_ID),
        },
        epoch,
    )
    .unwrap();
    assert_eq!(state.players[0].hand.len(), 3);
    assert_undo_blocked(&state, &undo, "Motivation draw");

    // 2. I Feel No Pain with 1 wound in hand auto-discards and immediately draws 1 card
    let mut state = base_playing_state(Hero::Tovak);
    state.players[0].hand = vec![CardId::from(WOUND_CARD_ID)];
    state.players[0]
        .skills
        .push(SkillId::from(TOVAK_I_FEEL_NO_PAIN_ID));
    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::UseSkill {
            skill_id: SkillId::from(TOVAK_I_FEEL_NO_PAIN_ID),
        },
        epoch,
    )
    .unwrap();
    assert_eq!(state.players[0].hand, vec![CardId::from(RAGE_ID)]);
    assert_undo_blocked(&state, &undo, "I Feel No Pain single-card draw");
}

#[test]
fn regenerate_bonus_draw_clears_undo_stack() {
    // Single mana source (auto-resolve via UseSkill) with matching Red bonus color draws 1 card
    let mut state = base_playing_state(Hero::Krang);
    state.players[0].hand = vec![CardId::from(WOUND_CARD_ID)];
    state.players[0]
        .skills
        .push(SkillId::from(KRANG_REGENERATE_ID));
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
            skill_id: SkillId::from(KRANG_REGENERATE_ID),
        },
        epoch,
    )
    .unwrap();
    assert_eq!(state.players[0].hand, vec![CardId::from(RAGE_ID)]);
    assert_undo_blocked(&state, &undo, "Regenerate auto-resolve bonus draw");

    // Multiple mana sources (ResolveChoice) picking Red bonus color draws 1 card
    let mut state = base_playing_state(Hero::Krang);
    state.players[0].hand = vec![CardId::from(WOUND_CARD_ID)];
    state.players[0]
        .skills
        .push(SkillId::from(KRANG_REGENERATE_ID));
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
            skill_id: SkillId::from(KRANG_REGENERATE_ID),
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
    assert_eq!(state.players[0].hand, vec![CardId::from(RAGE_ID)]);
    assert_undo_blocked(&state, &undo, "Regenerate choice bonus draw");
}

#[test]
fn cure_and_rush_of_adrenaline_draws_clear_undo_stack() {
    // 1. Cure basic heals wound and draws 1 card
    let mut state = base_playing_state(Hero::Arythea);
    state.players[0].hand = vec![CardId::from(CURE_ID), CardId::from(WOUND_CARD_ID)];
    state.players[0].pure_mana.push(ManaToken {
        color: ManaColor::White,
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
            card_id: CardId::from(CURE_ID),
        },
        epoch,
    )
    .unwrap();
    assert_eq!(state.players[0].hand, vec![CardId::from(RAGE_ID)]);
    assert_undo_blocked(&state, &undo, "Cure draw");

    // 2. Rush of Adrenaline retroactive draw when wound was received this turn
    let mut state = base_playing_state(Hero::Arythea);
    state.players[0].hand = vec![
        CardId::from(RUSH_OF_ADRENALINE_ID),
        CardId::from(WOUND_CARD_ID),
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
            card_id: CardId::from(RUSH_OF_ADRENALINE_ID),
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
        unit_id: UnitId::from(SCOUTS_UNIT_ID),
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
        token_id: EnemyTokenId::from(CROSSBOWMEN_TOKEN_ID),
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
    // 1. Mysterious Box reveals top artifact from offers.artifacts
    let mut state = base_playing_state(Hero::Arythea);
    state.players[0].hand = vec![CardId::from(MYSTERIOUS_BOX_ID)];
    state.offers.artifacts = vec![CardId::from(RUBY_RING_ID)];
    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(MYSTERIOUS_BOX_ID),
        },
        epoch,
    )
    .unwrap();
    assert_undo_blocked(&state, &undo, "Mysterious Box artifact reveal");

    // 2. Training replenishing AA offer from non-empty AA deck
    let mut state = base_playing_state(Hero::Arythea);
    state.players[0].hand = vec![CardId::from(TRAINING_ID), CardId::from(MARCH_ID)];
    state.offers.advanced_actions = vec![CardId::from(REFRESHING_WALK_ID)];
    state.decks.advanced_action_deck = vec![CardId::from(BLOOD_RAGE_ID)];
    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(TRAINING_ID),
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
    state.players[0].hand = vec![CardId::from(BOOK_OF_WISDOM_ID), CardId::from(MARCH_ID)];
    state.offers.advanced_actions = vec![CardId::from(REFRESHING_WALK_ID)];
    state.decks.advanced_action_deck = vec![CardId::from(BLOOD_RAGE_ID)];
    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(BOOK_OF_WISDOM_ID),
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

    // 4. Call to Arms powered (FreeRecruit) replenishing unit offer from non-empty unit deck
    let mut state = base_playing_state(Hero::Arythea);
    state.time_of_day = TimeOfDay::Night;
    state.players[0].hand = vec![CardId::from(CALL_TO_ARMS_ID)];
    state.players[0].command_tokens = 2;
    state.offers.units = vec![UnitId::from(PEASANTS_UNIT_ID)];
    state.decks.unit_deck = vec![UnitId::from(FORESTERS_UNIT_ID)];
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
            card_id: CardId::from(CALL_TO_ARMS_ID),
            mana_color: Some(BasicManaColor::White),
        },
        epoch,
    )
    .unwrap();
    assert_undo_blocked(&state, &undo, "Call to Arms powered unit deck replenish");
}

#[test]
fn rng_die_rolls_and_basic_meditation_clear_undo_stack() {
    // 1. Mana Storm basic rerolls source die
    let mut state = base_playing_state(Hero::Arythea);
    state.players[0].hand = vec![CardId::from(MANA_STORM_ID)];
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
            card_id: CardId::from(MANA_STORM_ID),
        },
        epoch,
    )
    .unwrap();
    assert_undo_blocked(&state, &undo, "Mana Storm basic die reroll");

    // 2. Source Opening rerolls chosen source die
    let mut state = base_playing_state(Hero::Goldyx);
    state.players[0]
        .skills
        .push(SkillId::from(GOLDYX_SOURCE_OPENING_ID));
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
            skill_id: SkillId::from(GOLDYX_SOURCE_OPENING_ID),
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
    assert_undo_blocked(&state, &undo, "Source Opening die reroll");

    // 3. Basic Meditation randomly selects up to 2 cards from discard
    let mut state = base_playing_state(Hero::Arythea);
    state.players[0].hand = vec![CardId::from(MEDITATION_ID)];
    state.players[0].discard = vec![
        CardId::from(MARCH_ID),
        CardId::from(RAGE_ID),
        CardId::from(SWIFTNESS_ID),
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
            card_id: CardId::from(MEDITATION_ID),
        },
        epoch,
    )
    .unwrap();
    assert_undo_blocked(&state, &undo, "Basic Meditation random discard selection");

    // 4. Endless Gem Pouch (RollForCrystals) rolls mana dice
    let mut state = base_playing_state(Hero::Arythea);
    state.players[0].hand = vec![CardId::from(ENDLESS_GEM_POUCH_ID)];
    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(ENDLESS_GEM_POUCH_ID),
        },
        epoch,
    )
    .unwrap();
    assert_undo_blocked(&state, &undo, "Endless Gem Pouch RollForCrystals");

    // 5. Horn of Wrath (RollDieForWound & ChooseBonusWithRisk) in combat rolls mana dice
    let mut state = base_playing_state(Hero::Arythea);
    state.players[0].hand = vec![CardId::from(HORN_OF_WRATH_ID)];
    execute_enter_combat(
        &mut state,
        0,
        &[EnemyTokenId::from(PROWLERS_TOKEN_ID)],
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
            card_id: CardId::from(HORN_OF_WRATH_ID),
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
    state.players[0].hand = vec![CardId::from(TRANQUILITY_ID), CardId::from(WOUND_CARD_ID)];
    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(TRANQUILITY_ID),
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
        vec![CardId::from(WOUND_CARD_ID), CardId::from(RAGE_ID)]
    );
    assert_undo_blocked(&state, &undo, "Tranquility Draw option");
}

#[test]
fn non_revealing_actions_remain_reversible() {
    // 1. Regenerate spending non-bonus color (Blue for Krang) heals wound without drawing
    let mut state = base_playing_state(Hero::Krang);
    state.players[0].hand = vec![CardId::from(WOUND_CARD_ID)];
    state.players[0]
        .skills
        .push(SkillId::from(KRANG_REGENERATE_ID));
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
            skill_id: SkillId::from(KRANG_REGENERATE_ID),
        },
        epoch,
    )
    .unwrap();
    assert!(state.players[0].hand.is_empty());
    assert_undo_allowed(&state, &undo, "Regenerate without bonus draw");

    // 2. Source Opening choosing Skip (last option) does not reroll any die
    let mut state = base_playing_state(Hero::Goldyx);
    state.players[0]
        .skills
        .push(SkillId::from(GOLDYX_SOURCE_OPENING_ID));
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
            skill_id: SkillId::from(GOLDYX_SOURCE_OPENING_ID),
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
    assert_undo_allowed(&state, &undo, "Source Opening skip option");

    // 3. Powered Meditation (manual discard selection, no RNG) remains reversible
    let mut state = base_playing_state(Hero::Arythea);
    state.time_of_day = TimeOfDay::Night;
    state.players[0].hand = vec![CardId::from(MEDITATION_ID)];
    state.players[0].discard = vec![CardId::from(MARCH_ID), CardId::from(RAGE_ID)];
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
            card_id: CardId::from(MEDITATION_ID),
            mana_color: Some(BasicManaColor::Green),
        },
        epoch,
    )
    .unwrap();
    assert_undo_allowed(&state, &undo, "Powered Meditation");

    // 4. Training when AA deck is empty (no new card revealed) remains reversible
    let mut state = base_playing_state(Hero::Arythea);
    state.players[0].hand = vec![CardId::from(TRAINING_ID), CardId::from(MARCH_ID)];
    state.offers.advanced_actions = vec![CardId::from(REFRESHING_WALK_ID)];
    state.decks.advanced_action_deck.clear();
    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(TRAINING_ID),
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
    state.players[0].hand = vec![CardId::from(FIREBALL_ID)];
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
        &[EnemyTokenId::from(PROWLERS_TOKEN_ID)],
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
            card_id: CardId::from(FIREBALL_ID),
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
        CardId::from(MARCH_ID),
        CardId::from(WOUND_CARD_ID),
        CardId::from(WOUND_CARD_ID),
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
    // 1. Horn of Wrath powered (ChooseBonusWithRisk) initial roll blocks undo;
    //    if roll succeeded (choice offered), choosing "stop" is reversible while "roll again" blocks undo
    let mut state = base_playing_state(Hero::Arythea);
    state.rng = mk_types::rng::RngState::new(1);
    state.players[0].hand = vec![CardId::from(HORN_OF_WRATH_ID)];
    execute_enter_combat(
        &mut state,
        0,
        &[EnemyTokenId::from(PROWLERS_TOKEN_ID)],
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
            card_id: CardId::from(HORN_OF_WRATH_ID),
            mana_color: None,
        },
        epoch,
    )
    .unwrap();
    assert_undo_blocked(&state, &undo, "Horn of Wrath powered ChooseBonusWithRisk initial roll");

    // 2. Cure with empty deck heals wound without drawing -> remains reversible
    let mut state = base_playing_state(Hero::Arythea);
    state.players[0].deck.clear();
    state.players[0].hand = vec![CardId::from(CURE_ID), CardId::from(WOUND_CARD_ID)];
    state.players[0].pure_mana.push(ManaToken {
        color: ManaColor::White,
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
            card_id: CardId::from(CURE_ID),
        },
        epoch,
    )
    .unwrap();
    assert!(state.players[0].hand.is_empty());
    assert_undo_allowed(&state, &undo, "Cure with empty deck");

    // 3. Rush of Adrenaline with 0 wounds received pushes modifier only -> remains reversible
    let mut state = base_playing_state(Hero::Arythea);
    state.players[0].hand = vec![CardId::from(RUSH_OF_ADRENALINE_ID)];
    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(RUSH_OF_ADRENALINE_ID),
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
        token_id: EnemyTokenId::from(CROSSBOWMEN_TOKEN_ID),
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
