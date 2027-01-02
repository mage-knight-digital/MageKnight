//! Regression tests for Krang's Mana Enhancement triggering across all
//! basic-mana-spending mechanics (#1876).

use arrayvec::ArrayVec;
use mk_data::cards::{
    CARD_BLOOD_OF_ANCIENTS, CARD_BLOOD_RAGE, CARD_BLOOD_RITUAL, CARD_CRYSTALLIZE,
    CARD_GOLDYX_CRYSTAL_JOY, CARD_ICE_SHIELD, CARD_INTIMIDATE, CARD_MANA_BOLT, CARD_MARCH,
    CARD_PURE_MAGIC, CARD_SNOWSTORM, CARD_WOUND,
};
use mk_data::enemies::ENEMY_PROWLERS;
use mk_data::skills::{
    SKILL_GOLDYX_UNIVERSAL_POWER, SKILL_KRANG_MANA_ENHANCEMENT, SKILL_KRANG_REGENERATE,
};
use mk_data::units::UNIT_ALTEM_MAGES;
use mk_engine::action_pipeline::apply_legal_action;
use mk_engine::legal_actions::enumerate_legal_actions_with_undo;
use mk_engine::setup::create_solo_game;
use mk_engine::undo::UndoStack;
use mk_data::levels::LEVEL_THRESHOLDS;
use mk_types::enums::{
    BasicManaColor, CombatPhase, Hero, ManaColor, ManaSourceType, RoundPhase, SiteType, Terrain,
    TileId, TimeOfDay, UnitState,
};
use mk_types::hex::HexCoord;
use mk_types::ids::{
    CardId, CombatInstanceId, EnemyId, ModifierId, RuinsTokenId, SkillId, SourceDieId, UnitId,
    UnitInstanceId,
};
use mk_types::legal_action::{LegalAction, ManaSourceInfo};
use mk_types::modifier::{
    ActiveModifier, ModifierDuration, ModifierEffect, ModifierScope, ModifierSource, RuleOverride,
};
use mk_types::pending::{ActivePending, AltemMagesManaScaling, ChoiceResolution, UnitAbilityChoiceOption};
use mk_types::state::{
    CombatEnemy, CombatState, Crystals, GameState, HexState, InteractiveSkillPayload,
    LiberationSite, MagicalSeal, ManaToken, ManaTokenSource, PlayerFlags, PlayerUnit, RuinsToken,
    Site, SourceDie,
};

const DIE_BLACK: &str = "die_black";
const ENEMY_INST_0: &str = "enemy_0";
const MOD_BLACK_WILD: &str = "mod_black_wild";
const UNIT_INST_AM: &str = "unit_am";
const ALTAR_BLUE: &str = "altar_blue";
const ALTAR_ALL_COLORS: &str = "altar_all_colors";

fn setup_krang_state(hand: &[&str], time_of_day: TimeOfDay) -> GameState {
    let mut state = create_solo_game(42, Hero::Krang);
    state.round_phase = RoundPhase::PlayerTurns;
    state.time_of_day = time_of_day;
    state.source.dice.clear();
    state.players[0].pure_mana.clear();
    state.players[0].crystals = Crystals::default();
    state.players[0].spent_crystals_this_turn = Crystals::default();
    state.players[0].skills = vec![SkillId::from(SKILL_KRANG_MANA_ENHANCEMENT)];
    state.players[0].hand = hand.iter().map(|id| CardId::from(*id)).collect();
    state
}

fn give_token(state: &mut GameState, color: ManaColor) {
    state.players[0].pure_mana.push(ManaToken {
        color,
        source: ManaTokenSource::Effect,
        cannot_power_spells: false,
    });
}

fn add_die(state: &mut GameState, id: &str, color: ManaColor) {
    state.source.dice.push(SourceDie {
        id: SourceDieId::from(id),
        color,
        is_depleted: false,
        taken_by_player_id: None,
    });
}

fn push_black_as_any_color(state: &mut GameState) {
    let player_id = state.players[0].id.clone();
    state.active_modifiers.push(ActiveModifier {
        id: ModifierId::from(MOD_BLACK_WILD),
        source: ModifierSource::Card {
            card_id: CardId::from(CARD_PURE_MAGIC),
            player_id: player_id.clone(),
        },
        duration: ModifierDuration::Turn,
        scope: ModifierScope::SelfScope,
        effect: ModifierEffect::RuleOverride {
            rule: RuleOverride::BlackAsAnyColor,
        },
        created_at_round: state.round,
        created_by_player_id: player_id,
    });
}

fn enter_combat(state: &mut GameState, phase: CombatPhase) {
    state.combat = Some(Box::new(CombatState {
        phase,
        enemies: vec![CombatEnemy {
            instance_id: CombatInstanceId::from(ENEMY_INST_0),
            enemy_id: EnemyId::from(ENEMY_PROWLERS),
            is_blocked: false,
            is_defeated: false,
            damage_assigned: false,
            is_required_for_conquest: false,
            summoned_by_instance_id: None,
            is_summoner_hidden: false,
            attacks_blocked: vec![false],
            attacks_damage_assigned: vec![false],
            attacks_cancelled: vec![false],
            origin: Default::default(),
        }],
        ..CombatState::default()
    }));
}

fn add_altem_mages(state: &mut GameState) {
    let level = mk_data::units::get_unit(UNIT_ALTEM_MAGES)
        .expect("known unit")
        .level;
    state.players[0].units.push(PlayerUnit {
        instance_id: UnitInstanceId::from(UNIT_INST_AM),
        unit_id: UnitId::from(UNIT_ALTEM_MAGES),
        level,
        state: UnitState::Ready,
        wounded: false,
        poisoned: false,
        used_resistance_this_combat: false,
        used_ability_indices: Vec::new(),
        mana_token: None,
    });
}

fn marked_mana_enhancement(state: &GameState) -> Option<BasicManaColor> {
    state
        .interactive_skill_center
        .iter()
        .find_map(|p| match p.payload {
            InteractiveSkillPayload::ManaEnhancement { marked_color } => Some(marked_color),
            _ => None,
        })
}

fn apply_action(
    state: &mut GameState,
    undo: &mut UndoStack,
    action: &LegalAction,
) -> mk_engine::action_pipeline::ApplyResult {
    let epoch = state.action_epoch;
    apply_legal_action(state, undo, 0, action, epoch).unwrap()
}

fn apply_enumerated<F>(state: &mut GameState, undo: &mut UndoStack, pred: F)
where
    F: Fn(&LegalAction) -> bool,
{
    let legal = enumerate_legal_actions_with_undo(state, 0, undo);
    let action = legal
        .actions
        .iter()
        .find(|a| pred(a))
        .unwrap_or_else(|| panic!("expected legal action not found in {:?}", legal.actions))
        .clone();
    apply_action(state, undo, &action);
}

fn assert_no_mana_enhancement(state: &GameState) {
    assert_eq!(marked_mana_enhancement(state), None);
    assert_eq!(state.players[0].crystals, Crystals::default());
    assert!(
        !state.players[0]
            .skill_cooldowns
            .used_this_round
            .iter()
            .any(|s| s.as_str() == SKILL_KRANG_MANA_ENHANCEMENT)
    );
}

fn place_player_on_site(state: &mut GameState, site_type: SiteType, ruins_token: Option<&str>) {
    let coord = HexCoord::new(5, 0);
    let hex = HexState {
        coord,
        terrain: Terrain::Plains,
        tile_id: TileId::StartingA,
        site: Some(Site {
            site_type,
            owner: None,
            is_conquered: site_type == SiteType::MageTower || site_type == SiteType::Graveyard,
            is_burned: false,
            is_secret: false,
            city_color: None,
            mine_color: None,
            deep_mine_colors: None,
        }),
        rampaging_enemies: ArrayVec::new(),
        enemies: ArrayVec::new(),
        ruins_token: ruins_token.map(|id| RuinsToken {
            token_id: RuinsTokenId::from(id),
            is_revealed: true,
        }),
        shield_tokens: Vec::new(),
    };
    state.map.hexes.insert(coord.key(), hex);
    state.players[0].position = Some(coord);
}

// =============================================================================
// 1. Pure Magic (auto, choice, Gold/Black wild controls, nested deferral)
// =============================================================================

#[test]
fn pure_magic_auto_spend_triggers_mana_enhancement() {
    let mut state = setup_krang_state(&[CARD_PURE_MAGIC], TimeOfDay::Day);
    give_token(&mut state, ManaColor::Green);
    let mut undo = UndoStack::new();
    let res = apply_action(
        &mut state,
        &mut undo,
        &LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_PURE_MAGIC),
        },
    );

    assert_eq!(state.players[0].move_points, 4);
    assert_eq!(marked_mana_enhancement(&state), Some(BasicManaColor::Green));
    assert_eq!(state.players[0].crystals.green, 1);
    assert!(
        res.events.iter().any(|e| matches!(
            e,
            mk_types::events::GameEvent::ChoiceResolved { choice_index: 0, .. }
        )),
        "auto-resolved PureMagic must preserve GameEvent::ChoiceResolved emission"
    );
}

#[test]
fn pure_magic_choice_gold_and_black_wild_controls() {
    // Explicit choice: Green + White -> choose White.
    let mut state = setup_krang_state(&[CARD_PURE_MAGIC], TimeOfDay::Day);
    give_token(&mut state, ManaColor::Green);
    give_token(&mut state, ManaColor::White);
    let mut undo = UndoStack::new();
    apply_action(
        &mut state,
        &mut undo,
        &LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_PURE_MAGIC),
        },
    );
    let white_idx = match &state.players[0].pending.active {
        Some(ActivePending::Choice(choice)) => match &choice.resolution {
            ChoiceResolution::PureMagicConsume { token_colors } => token_colors
                .iter()
                .position(|&c| c == ManaColor::White)
                .expect("White choice"),
            other => panic!("unexpected resolution: {other:?}"),
        },
        other => panic!("expected PureMagicConsume choice, got {other:?}"),
    };
    apply_action(
        &mut state,
        &mut undo,
        &LegalAction::ResolveChoice {
            choice_index: white_idx,
        },
    );
    assert_eq!(state.players[0].influence_points, 4);
    assert_eq!(marked_mana_enhancement(&state), Some(BasicManaColor::White));
    assert_eq!(state.players[0].crystals.white, 1);

    // Gold control: only Gold token -> no Mana Enhancement.
    let mut gold = setup_krang_state(&[CARD_PURE_MAGIC], TimeOfDay::Day);
    give_token(&mut gold, ManaColor::Gold);
    let mut undo = UndoStack::new();
    apply_action(
        &mut gold,
        &mut undo,
        &LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_PURE_MAGIC),
        },
    );
    apply_action(&mut gold, &mut undo, &LegalAction::ResolveChoice { choice_index: 0 });
    assert_no_mana_enhancement(&gold);

    // Black wild Source die control under BlackAsAnyColor -> no Mana Enhancement.
    let mut black = setup_krang_state(&[CARD_PURE_MAGIC], TimeOfDay::Day);
    push_black_as_any_color(&mut black);
    add_die(&mut black, DIE_BLACK, ManaColor::Black);
    let mut undo = UndoStack::new();
    apply_action(
        &mut black,
        &mut undo,
        &LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_PURE_MAGIC),
        },
    );
    apply_action(&mut black, &mut undo, &LegalAction::ResolveChoice { choice_index: 0 });
    assert_no_mana_enhancement(&black);
}

#[test]
fn pure_magic_powered_defers_nested_mana_enhancement_behind_outer_color() {
    // Power with Blue + nested auto Green -> outer Blue wins.
    let mut blue_outer = setup_krang_state(&[CARD_PURE_MAGIC], TimeOfDay::Day);
    give_token(&mut blue_outer, ManaColor::Blue);
    give_token(&mut blue_outer, ManaColor::Green);
    let mut undo = UndoStack::new();
    apply_action(
        &mut blue_outer,
        &mut undo,
        &LegalAction::PlayCardPowered {
            hand_index: 0,
            card_id: CardId::from(CARD_PURE_MAGIC),
            mana_color: Some(BasicManaColor::Blue),
        },
    );
    assert_eq!(blue_outer.players[0].move_points, 7);
    assert_eq!(marked_mana_enhancement(&blue_outer), Some(BasicManaColor::Blue));
    assert_eq!(blue_outer.players[0].crystals.blue, 1);
    assert_eq!(blue_outer.players[0].crystals.green, 0);

    // Power with Gold + nested auto Green -> outer Gold skipped, nested Green wins.
    let mut gold_outer = setup_krang_state(&[CARD_PURE_MAGIC], TimeOfDay::Day);
    give_token(&mut gold_outer, ManaColor::Gold);
    give_token(&mut gold_outer, ManaColor::Green);
    let mut undo = UndoStack::new();
    apply_action(
        &mut gold_outer,
        &mut undo,
        &LegalAction::PlayCardPowered {
            hand_index: 0,
            card_id: CardId::from(CARD_PURE_MAGIC),
            mana_color: Some(BasicManaColor::Blue),
        },
    );
    assert_eq!(gold_outer.players[0].move_points, 7);
    assert_eq!(marked_mana_enhancement(&gold_outer), Some(BasicManaColor::Green));
    assert_eq!(gold_outer.players[0].crystals.green, 1);
    assert_eq!(gold_outer.players[0].crystals.blue, 0);
}

// =============================================================================
// 2. Mana Bolt (auto, choice, Gold/Black wild controls, nested deferral)
// =============================================================================

#[test]
fn mana_bolt_auto_choice_gold_black_and_powered_deferral() {
    // Auto spend in combat: Gold pays the Spell's Blue cast cost (no trigger), Red pays Mana Bolt's second mana.
    let mut auto_s = setup_krang_state(&[CARD_MANA_BOLT], TimeOfDay::Day);
    enter_combat(&mut auto_s, CombatPhase::Attack);
    give_token(&mut auto_s, ManaColor::Gold);
    give_token(&mut auto_s, ManaColor::Red);
    let mut undo = UndoStack::new();
    let auto_res = apply_action(
        &mut auto_s,
        &mut undo,
        &LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_MANA_BOLT),
        },
    );
    assert!(auto_s.players[0].pending.active.is_none(), "single remaining Red token should auto-resolve");
    assert!(
        auto_res.events.iter().any(|e| matches!(
            e,
            mk_types::events::GameEvent::ChoiceResolved { choice_index: 0, .. }
        )),
        "auto-resolved ManaBolt must preserve GameEvent::ChoiceResolved emission"
    );
    assert_eq!(marked_mana_enhancement(&auto_s), Some(BasicManaColor::Red));
    assert_eq!(auto_s.players[0].crystals.red, 1);

    // Explicit choice: Gold pays cast cost, Blue + Red remain -> pick Red.
    let mut choice_s = setup_krang_state(&[CARD_MANA_BOLT], TimeOfDay::Day);
    enter_combat(&mut choice_s, CombatPhase::Attack);
    give_token(&mut choice_s, ManaColor::Gold);
    give_token(&mut choice_s, ManaColor::Blue);
    give_token(&mut choice_s, ManaColor::Red);
    let mut undo = UndoStack::new();
    apply_action(
        &mut choice_s,
        &mut undo,
        &LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_MANA_BOLT),
        },
    );
    let gold_cast_idx = match &choice_s.players[0].pending.active {
        Some(ActivePending::Choice(choice)) => match &choice.resolution {
            ChoiceResolution::ManaSourceSelect { payments, .. } => payments
                .iter()
                .position(|p| p.colored_source().color() == ManaColor::Gold)
                .expect("Gold cast option"),
            other => panic!("expected ManaSourceSelect, got {other:?}"),
        },
        other => panic!("expected ManaSourceSelect, got {other:?}"),
    };
    apply_action(
        &mut choice_s,
        &mut undo,
        &LegalAction::ResolveChoice {
            choice_index: gold_cast_idx,
        },
    );
    let red_idx = match &choice_s.players[0].pending.active {
        Some(ActivePending::Choice(choice)) => match &choice.resolution {
            ChoiceResolution::ManaBoltTokenSelect { token_options } => token_options
                .iter()
                .position(|&(c, _, _, _)| c == ManaColor::Red)
                .expect("Red choice"),
            other => panic!("unexpected resolution: {other:?}"),
        },
        other => panic!("expected ManaBoltTokenSelect, got {other:?}"),
    };
    apply_action(
        &mut choice_s,
        &mut undo,
        &LegalAction::ResolveChoice {
            choice_index: red_idx,
        },
    );
    assert_eq!(marked_mana_enhancement(&choice_s), Some(BasicManaColor::Red));
    assert_eq!(choice_s.players[0].crystals.red, 1);
    assert_eq!(choice_s.players[0].crystals.blue, 0);

    // Gold control: 2 Gold tokens (1 for cast, 1 for second mana) -> no Mana Enhancement.
    let mut gold = setup_krang_state(&[CARD_MANA_BOLT], TimeOfDay::Day);
    enter_combat(&mut gold, CombatPhase::Attack);
    give_token(&mut gold, ManaColor::Gold);
    give_token(&mut gold, ManaColor::Gold);
    let mut undo = UndoStack::new();
    apply_action(
        &mut gold,
        &mut undo,
        &LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_MANA_BOLT),
        },
    );
    apply_action(&mut gold, &mut undo, &LegalAction::ResolveChoice { choice_index: 0 });
    assert_no_mana_enhancement(&gold);

    // Black wild die control: Gold pays cast cost, Black wild die pays second mana -> no Mana Enhancement.
    let mut black = setup_krang_state(&[CARD_MANA_BOLT], TimeOfDay::Day);
    enter_combat(&mut black, CombatPhase::Attack);
    push_black_as_any_color(&mut black);
    give_token(&mut black, ManaColor::Gold);
    add_die(&mut black, DIE_BLACK, ManaColor::Black);
    let mut undo = UndoStack::new();
    apply_action(
        &mut black,
        &mut undo,
        &LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_MANA_BOLT),
        },
    );
    apply_action(&mut black, &mut undo, &LegalAction::ResolveChoice { choice_index: 0 });
    assert_no_mana_enhancement(&black);

    // Powered (Night): Blue + Black cast cost + nested auto Red -> outer Blue wins.
    let mut blue_outer = setup_krang_state(&[CARD_MANA_BOLT], TimeOfDay::Night);
    enter_combat(&mut blue_outer, CombatPhase::Attack);
    give_token(&mut blue_outer, ManaColor::Blue);
    give_token(&mut blue_outer, ManaColor::Black);
    give_token(&mut blue_outer, ManaColor::Red);
    let mut undo = UndoStack::new();
    apply_action(
        &mut blue_outer,
        &mut undo,
        &LegalAction::PlayCardPowered {
            hand_index: 0,
            card_id: CardId::from(CARD_MANA_BOLT),
            mana_color: Some(BasicManaColor::Blue),
        },
    );
    assert_eq!(marked_mana_enhancement(&blue_outer), Some(BasicManaColor::Blue));
    assert_eq!(blue_outer.players[0].crystals.blue, 1);
    assert_eq!(blue_outer.players[0].crystals.red, 0);

    // Powered (Night) with Black wild die covering Blue + Black token + nested auto Red:
    // outer Black does not trigger Mana Enhancement, so deferred nested Red wins.
    let mut black_outer = setup_krang_state(&[CARD_MANA_BOLT], TimeOfDay::Night);
    enter_combat(&mut black_outer, CombatPhase::Attack);
    push_black_as_any_color(&mut black_outer);
    add_die(&mut black_outer, DIE_BLACK, ManaColor::Black);
    give_token(&mut black_outer, ManaColor::Black);
    give_token(&mut black_outer, ManaColor::Red);
    let mut undo = UndoStack::new();
    apply_action(
        &mut black_outer,
        &mut undo,
        &LegalAction::PlayCardPowered {
            hand_index: 0,
            card_id: CardId::from(CARD_MANA_BOLT),
            mana_color: Some(BasicManaColor::Blue),
        },
    );
    assert_eq!(marked_mana_enhancement(&black_outer), Some(BasicManaColor::Red));
    assert_eq!(black_outer.players[0].crystals.red, 1);
    assert_eq!(black_outer.players[0].crystals.blue, 0);
}

// =============================================================================
// 3. Crystallize / Crystal Joy / Blood Ritual (ConvertManaToCrystal)
// =============================================================================

#[test]
fn crystallize_crystal_joy_and_blood_ritual_mana_enhancement() {
    // Auto-resolved Crystallize: Blue token -> +1 from Crystallize + +1 from Mana Enhancement.
    let mut auto_s = setup_krang_state(&[CARD_CRYSTALLIZE], TimeOfDay::Day);
    give_token(&mut auto_s, ManaColor::Blue);
    let mut undo = UndoStack::new();
    apply_action(
        &mut auto_s,
        &mut undo,
        &LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_CRYSTALLIZE),
        },
    );
    assert_eq!(marked_mana_enhancement(&auto_s), Some(BasicManaColor::Blue));
    assert_eq!(auto_s.players[0].crystals.blue, 2);

    // Explicit choice via Crystal Joy basic: Blue + White -> choose White.
    let mut cj = setup_krang_state(&[CARD_GOLDYX_CRYSTAL_JOY], TimeOfDay::Day);
    give_token(&mut cj, ManaColor::Blue);
    give_token(&mut cj, ManaColor::White);
    let mut undo = UndoStack::new();
    apply_action(
        &mut cj,
        &mut undo,
        &LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_GOLDYX_CRYSTAL_JOY),
        },
    );
    assert!(matches!(
        &cj.players[0].pending.active,
        Some(ActivePending::Choice(c)) if matches!(c.resolution, ChoiceResolution::CrystallizeConsume)
    ));
    // Options follow ALL_BASIC_MANA_COLORS order: [Blue, White] -> index 1 is White.
    apply_action(&mut cj, &mut undo, &LegalAction::ResolveChoice { choice_index: 1 });
    assert_eq!(marked_mana_enhancement(&cj), Some(BasicManaColor::White));
    assert_eq!(cj.players[0].crystals.white, 2);
    assert_eq!(cj.players[0].crystals.blue, 0);

    // Gold control: Crystallize with only Gold token gains 1 crystal, no Mana Enhancement.
    let mut gold = setup_krang_state(&[CARD_CRYSTALLIZE], TimeOfDay::Day);
    give_token(&mut gold, ManaColor::Gold);
    let mut undo = UndoStack::new();
    apply_action(
        &mut gold,
        &mut undo,
        &LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_CRYSTALLIZE),
        },
    );
    apply_action(&mut gold, &mut undo, &LegalAction::ResolveChoice { choice_index: 0 });
    assert!(marked_mana_enhancement(&gold).is_none());
    assert_eq!(gold.players[0].crystals.red, 1);

    // Black wild die control: no Mana Enhancement.
    let mut black = setup_krang_state(&[CARD_CRYSTALLIZE], TimeOfDay::Day);
    push_black_as_any_color(&mut black);
    add_die(&mut black, DIE_BLACK, ManaColor::Black);
    let mut undo = UndoStack::new();
    apply_action(
        &mut black,
        &mut undo,
        &LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_CRYSTALLIZE),
        },
    );
    apply_action(&mut black, &mut undo, &LegalAction::ResolveChoice { choice_index: 0 });
    assert!(marked_mana_enhancement(&black).is_none());
    assert_eq!(black.players[0].crystals.red, 1);

    // Nested Blood Ritual powered with Red: outer Red claims Mana Enhancement over nested Blue.
    let mut br_red = setup_krang_state(&[CARD_BLOOD_RITUAL], TimeOfDay::Day);
    give_token(&mut br_red, ManaColor::Red);
    let mut undo = UndoStack::new();
    apply_action(
        &mut br_red,
        &mut undo,
        &LegalAction::PlayCardPowered {
            hand_index: 0,
            card_id: CardId::from(CARD_BLOOD_RITUAL),
            mana_color: Some(BasicManaColor::Red),
        },
    );
    // Pick 3 Blue tokens (ALL_BASIC_MANA_COLORS: Red=0, Blue=1, Green=2, White=3).
    for _ in 0..3 {
        apply_action(&mut br_red, &mut undo, &LegalAction::ResolveChoice { choice_index: 1 });
    }
    // Choose ConvertManaToCrystal (choice 0).
    apply_action(&mut br_red, &mut undo, &LegalAction::ResolveChoice { choice_index: 0 });
    assert_eq!(marked_mana_enhancement(&br_red), Some(BasicManaColor::Red));
    assert_eq!(br_red.players[0].crystals.red, 1);
    assert_eq!(br_red.players[0].crystals.blue, 1);

    // Nested Blood Ritual powered with Gold: outer Gold skipped, nested Blue claims Mana Enhancement.
    let mut br_gold = setup_krang_state(&[CARD_BLOOD_RITUAL], TimeOfDay::Day);
    give_token(&mut br_gold, ManaColor::Gold);
    let mut undo = UndoStack::new();
    apply_action(
        &mut br_gold,
        &mut undo,
        &LegalAction::PlayCardPowered {
            hand_index: 0,
            card_id: CardId::from(CARD_BLOOD_RITUAL),
            mana_color: Some(BasicManaColor::Red),
        },
    );
    for _ in 0..3 {
        apply_action(&mut br_gold, &mut undo, &LegalAction::ResolveChoice { choice_index: 1 });
    }
    apply_action(&mut br_gold, &mut undo, &LegalAction::ResolveChoice { choice_index: 0 });
    assert_eq!(marked_mana_enhancement(&br_gold), Some(BasicManaColor::Blue));
    assert_eq!(br_gold.players[0].crystals.blue, 2);
    assert_eq!(br_gold.players[0].crystals.red, 0);
}

// =============================================================================
// 4. Blood of Ancients (basic) — auto, AaSelect pending, choice, checkpoint, controls
// =============================================================================

#[test]
fn blood_of_ancients_basic_mana_enhancement_and_checkpoint_order() {
    // Auto single option with AA offer replenishment checkpoint: Red triggers BEFORE checkpoint.
    let mut auto_cp = setup_krang_state(&[CARD_BLOOD_OF_ANCIENTS], TimeOfDay::Day);
    auto_cp.offers.advanced_actions = vec![CardId::from(CARD_BLOOD_RAGE)];
    auto_cp.decks.advanced_action_deck = vec![CardId::from(CARD_INTIMIDATE)];
    give_token(&mut auto_cp, ManaColor::Red);
    let mut undo = UndoStack::new();
    apply_action(
        &mut auto_cp,
        &mut undo,
        &LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_BLOOD_OF_ANCIENTS),
        },
    );
    assert_eq!(marked_mana_enhancement(&auto_cp), Some(BasicManaColor::Red));
    assert_eq!(auto_cp.players[0].crystals.red, 1);
    assert!(auto_cp.players[0].hand.contains(&CardId::from(CARD_BLOOD_RAGE)));
    assert!(!undo.can_undo(), "AA offer replenishment must checkpoint after Mana Enhancement");

    // Auto single option with 2 matching AAs: Mana Enhancement fires while BloodBasicAaSelect is pending.
    let mut aa_pending = setup_krang_state(&[CARD_BLOOD_OF_ANCIENTS], TimeOfDay::Day);
    aa_pending.offers.advanced_actions =
        vec![CardId::from(CARD_BLOOD_RAGE), CardId::from(CARD_INTIMIDATE)];
    give_token(&mut aa_pending, ManaColor::Red);
    let mut undo = UndoStack::new();
    apply_action(
        &mut aa_pending,
        &mut undo,
        &LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_BLOOD_OF_ANCIENTS),
        },
    );
    assert!(matches!(
        &aa_pending.players[0].pending.active,
        Some(ActivePending::Choice(c)) if matches!(c.resolution, ChoiceResolution::BloodBasicAaSelect { color: BasicManaColor::Red })
    ));
    assert_eq!(marked_mana_enhancement(&aa_pending), Some(BasicManaColor::Red));
    assert_eq!(aa_pending.players[0].crystals.red, 1);

    // Explicit choice (BloodBasicManaSelect): Red + Blue offers -> choose Blue.
    let mut choice_s = setup_krang_state(&[CARD_BLOOD_OF_ANCIENTS], TimeOfDay::Day);
    choice_s.offers.advanced_actions =
        vec![CardId::from(CARD_BLOOD_RAGE), CardId::from(CARD_ICE_SHIELD)];
    choice_s.decks.advanced_action_deck = vec![CardId::from(CARD_INTIMIDATE)];
    give_token(&mut choice_s, ManaColor::Red);
    give_token(&mut choice_s, ManaColor::Blue);
    let mut undo = UndoStack::new();
    apply_action(
        &mut choice_s,
        &mut undo,
        &LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_BLOOD_OF_ANCIENTS),
        },
    );
    let blue_idx = match &choice_s.players[0].pending.active {
        Some(ActivePending::Choice(choice)) => match &choice.resolution {
            ChoiceResolution::BloodBasicManaSelect { mana_options } => mana_options
                .iter()
                .position(|&(_, c)| c == BasicManaColor::Blue)
                .expect("Blue option"),
            other => panic!("unexpected resolution: {other:?}"),
        },
        other => panic!("expected BloodBasicManaSelect, got {other:?}"),
    };
    apply_action(
        &mut choice_s,
        &mut undo,
        &LegalAction::ResolveChoice {
            choice_index: blue_idx,
        },
    );
    assert_eq!(marked_mana_enhancement(&choice_s), Some(BasicManaColor::Blue));
    assert_eq!(choice_s.players[0].crystals.blue, 1);
    assert!(!undo.can_undo(), "AA offer replenishment must checkpoint after Mana Enhancement");

    // Gold control: paying with Gold token does not trigger Mana Enhancement.
    let mut gold = setup_krang_state(&[CARD_BLOOD_OF_ANCIENTS], TimeOfDay::Day);
    gold.offers.advanced_actions = vec![CardId::from(CARD_BLOOD_RAGE)];
    give_token(&mut gold, ManaColor::Gold);
    let mut undo = UndoStack::new();
    apply_action(
        &mut gold,
        &mut undo,
        &LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_BLOOD_OF_ANCIENTS),
        },
    );
    assert!(gold.players[0].hand.contains(&CardId::from(CARD_BLOOD_RAGE)));
    assert_no_mana_enhancement(&gold);

    // Black wild die control: does not trigger Mana Enhancement.
    let mut black = setup_krang_state(&[CARD_BLOOD_OF_ANCIENTS], TimeOfDay::Day);
    black.offers.advanced_actions = vec![CardId::from(CARD_BLOOD_RAGE)];
    push_black_as_any_color(&mut black);
    add_die(&mut black, DIE_BLACK, ManaColor::Black);
    let mut undo = UndoStack::new();
    apply_action(
        &mut black,
        &mut undo,
        &LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_BLOOD_OF_ANCIENTS),
        },
    );
    assert!(black.players[0].hand.contains(&CardId::from(CARD_BLOOD_RAGE)));
    assert_no_mana_enhancement(&black);
}

// =============================================================================
// 5. Universal Power (auto, choice, Gold/Black controls, Undo)
// =============================================================================

#[test]
fn universal_power_auto_choice_controls_and_undo() {
    // Auto single option + Undo.
    let mut auto_s = setup_krang_state(&[CARD_MARCH], TimeOfDay::Day);
    auto_s.players[0]
        .skills
        .push(SkillId::from(SKILL_GOLDYX_UNIVERSAL_POWER));
    give_token(&mut auto_s, ManaColor::Blue);
    let mut undo = UndoStack::new();
    apply_action(
        &mut auto_s,
        &mut undo,
        &LegalAction::UseSkill {
            skill_id: SkillId::from(SKILL_GOLDYX_UNIVERSAL_POWER),
        },
    );
    assert_eq!(marked_mana_enhancement(&auto_s), Some(BasicManaColor::Blue));
    assert_eq!(auto_s.players[0].crystals.blue, 1);

    apply_action(&mut auto_s, &mut undo, &LegalAction::Undo);
    assert_no_mana_enhancement(&auto_s);
    assert_eq!(auto_s.players[0].pure_mana.len(), 1);

    // Explicit choice: Red + White -> choose Red.
    let mut choice_s = setup_krang_state(&[CARD_MARCH], TimeOfDay::Day);
    choice_s.players[0]
        .skills
        .push(SkillId::from(SKILL_GOLDYX_UNIVERSAL_POWER));
    give_token(&mut choice_s, ManaColor::Red);
    give_token(&mut choice_s, ManaColor::White);
    let mut undo = UndoStack::new();
    apply_action(
        &mut choice_s,
        &mut undo,
        &LegalAction::UseSkill {
            skill_id: SkillId::from(SKILL_GOLDYX_UNIVERSAL_POWER),
        },
    );
    let red_idx = match &choice_s.players[0].pending.active {
        Some(ActivePending::Choice(choice)) => match &choice.resolution {
            ChoiceResolution::UniversalPowerMana { available_colors } => available_colors
                .iter()
                .position(|&c| c == ManaColor::Red)
                .expect("Red choice"),
            other => panic!("unexpected resolution: {other:?}"),
        },
        other => panic!("expected UniversalPowerMana, got {other:?}"),
    };
    apply_action(
        &mut choice_s,
        &mut undo,
        &LegalAction::ResolveChoice {
            choice_index: red_idx,
        },
    );
    assert_eq!(marked_mana_enhancement(&choice_s), Some(BasicManaColor::Red));
    assert_eq!(choice_s.players[0].crystals.red, 1);

    // Gold control: only Gold token -> no Mana Enhancement.
    let mut gold = setup_krang_state(&[CARD_MARCH], TimeOfDay::Day);
    gold.players[0]
        .skills
        .push(SkillId::from(SKILL_GOLDYX_UNIVERSAL_POWER));
    give_token(&mut gold, ManaColor::Gold);
    let mut undo = UndoStack::new();
    apply_action(
        &mut gold,
        &mut undo,
        &LegalAction::UseSkill {
            skill_id: SkillId::from(SKILL_GOLDYX_UNIVERSAL_POWER),
        },
    );
    apply_action(&mut gold, &mut undo, &LegalAction::ResolveChoice { choice_index: 0 });
    assert_no_mana_enhancement(&gold);

    // Black wild die control -> no Mana Enhancement.
    let mut black = setup_krang_state(&[CARD_MARCH], TimeOfDay::Day);
    black.players[0]
        .skills
        .push(SkillId::from(SKILL_GOLDYX_UNIVERSAL_POWER));
    push_black_as_any_color(&mut black);
    add_die(&mut black, DIE_BLACK, ManaColor::Black);
    let mut undo = UndoStack::new();
    apply_action(
        &mut black,
        &mut undo,
        &LegalAction::UseSkill {
            skill_id: SkillId::from(SKILL_GOLDYX_UNIVERSAL_POWER),
        },
    );
    apply_action(&mut black, &mut undo, &LegalAction::ResolveChoice { choice_index: 0 });
    assert_no_mana_enhancement(&black);
}

// =============================================================================
// 6. Regenerate (auto, bonus-draw checkpoint, choice, controls, Undo)
// =============================================================================

#[test]
fn regenerate_auto_choice_controls_checkpoint_and_undo() {
    // Auto single option (Blue, no bonus draw) + Undo restores cleanly.
    let mut auto_s = setup_krang_state(&[CARD_WOUND], TimeOfDay::Day);
    auto_s.players[0].skills.push(SkillId::from(SKILL_KRANG_REGENERATE));
    give_token(&mut auto_s, ManaColor::Blue);
    let mut undo = UndoStack::new();
    apply_action(
        &mut auto_s,
        &mut undo,
        &LegalAction::UseSkill {
            skill_id: SkillId::from(SKILL_KRANG_REGENERATE),
        },
    );
    assert_eq!(marked_mana_enhancement(&auto_s), Some(BasicManaColor::Blue));
    assert_eq!(auto_s.players[0].crystals.blue, 1);

    apply_action(&mut auto_s, &mut undo, &LegalAction::Undo);
    assert_no_mana_enhancement(&auto_s);
    assert!(auto_s.players[0].hand.contains(&CardId::from(CARD_WOUND)));

    // Auto Red (bonus draw triggers set_checkpoint) -> Red triggers before checkpoint.
    let mut bonus = setup_krang_state(&[CARD_WOUND], TimeOfDay::Day);
    bonus.players[0].skills.push(SkillId::from(SKILL_KRANG_REGENERATE));
    bonus.players[0].deck = vec![CardId::from(CARD_MARCH)];
    give_token(&mut bonus, ManaColor::Red);
    let mut undo = UndoStack::new();
    apply_action(
        &mut bonus,
        &mut undo,
        &LegalAction::UseSkill {
            skill_id: SkillId::from(SKILL_KRANG_REGENERATE),
        },
    );
    assert_eq!(marked_mana_enhancement(&bonus), Some(BasicManaColor::Red));
    assert_eq!(bonus.players[0].crystals.red, 1);
    assert!(bonus.players[0].hand.contains(&CardId::from(CARD_MARCH)));
    assert!(!undo.can_undo(), "bonus draw must checkpoint after Mana Enhancement");

    // Explicit choice: Blue token + White crystal -> choose White crystal.
    let mut choice_s = setup_krang_state(&[CARD_WOUND], TimeOfDay::Day);
    choice_s.players[0].skills.push(SkillId::from(SKILL_KRANG_REGENERATE));
    give_token(&mut choice_s, ManaColor::Blue);
    choice_s.players[0].crystals.white = 1;
    let mut undo = UndoStack::new();
    apply_action(
        &mut choice_s,
        &mut undo,
        &LegalAction::UseSkill {
            skill_id: SkillId::from(SKILL_KRANG_REGENERATE),
        },
    );
    let white_idx = match &choice_s.players[0].pending.active {
        Some(ActivePending::Choice(choice)) => match &choice.resolution {
            ChoiceResolution::RegenerateMana { sources, .. } => sources
                .iter()
                .position(|s| {
                    matches!(
                        s,
                        mk_types::pending::RegenerateManaSource::Crystal(BasicManaColor::White)
                    )
                })
                .expect("White crystal option"),
            other => panic!("unexpected resolution: {other:?}"),
        },
        other => panic!("expected RegenerateMana, got {other:?}"),
    };
    apply_action(
        &mut choice_s,
        &mut undo,
        &LegalAction::ResolveChoice {
            choice_index: white_idx,
        },
    );
    assert_eq!(marked_mana_enhancement(&choice_s), Some(BasicManaColor::White));
    assert_eq!(choice_s.players[0].crystals.white, 1);
    assert_eq!(choice_s.players[0].spent_crystals_this_turn.white, 1);

    // Gold control -> draws bonus card, no Mana Enhancement.
    let mut gold = setup_krang_state(&[CARD_WOUND], TimeOfDay::Day);
    gold.players[0].skills.push(SkillId::from(SKILL_KRANG_REGENERATE));
    gold.players[0].deck = vec![CardId::from(CARD_MARCH)];
    give_token(&mut gold, ManaColor::Gold);
    let mut undo = UndoStack::new();
    apply_action(
        &mut gold,
        &mut undo,
        &LegalAction::UseSkill {
            skill_id: SkillId::from(SKILL_KRANG_REGENERATE),
        },
    );
    assert!(gold.players[0].hand.contains(&CardId::from(CARD_MARCH)));
    assert_no_mana_enhancement(&gold);

    // Black wild die control -> draws bonus card, no Mana Enhancement.
    let mut black = setup_krang_state(&[CARD_WOUND], TimeOfDay::Day);
    black.players[0].skills.push(SkillId::from(SKILL_KRANG_REGENERATE));
    black.players[0].deck = vec![CardId::from(CARD_MARCH)];
    push_black_as_any_color(&mut black);
    add_die(&mut black, DIE_BLACK, ManaColor::Black);
    let mut undo = UndoStack::new();
    apply_action(
        &mut black,
        &mut undo,
        &LegalAction::UseSkill {
            skill_id: SkillId::from(SKILL_KRANG_REGENERATE),
        },
    );
    assert!(black.players[0].hand.contains(&CardId::from(CARD_MARCH)));
    assert_no_mana_enhancement(&black);
}

// =============================================================================
// 7. Altem Mages ColdFire Blue / Red / Both scaling + Gold control + Undo
// =============================================================================

fn choose_altem_attack(
    state: &mut GameState,
    undo: &mut UndoStack,
    expected_scaling: AltemMagesManaScaling,
) {
    apply_enumerated(state, undo, |a| {
        matches!(
            a,
            LegalAction::ActivateUnit {
                unit_instance_id,
                ability_index: 1,
                ..
            } if unit_instance_id.as_str() == UNIT_INST_AM
        )
    });
    let idx = match &state.players[0].pending.active {
        Some(ActivePending::UnitAbilityChoice { options, .. }) => options
            .iter()
            .position(|opt| {
                matches!(
                    opt,
                    UnitAbilityChoiceOption::GainColdFireAttack { mana_cost, .. }
                        if *mana_cost == expected_scaling
                )
            })
            .expect("expected ColdFire attack scaling option"),
        other => panic!("expected UnitAbilityChoice, got {other:?}"),
    };
    apply_action(state, undo, &LegalAction::ResolveChoice { choice_index: idx });
}

#[test]
fn altem_mages_coldfire_mana_enhancement_plan_order_gold_and_undo() {
    // Blue scaling + Undo.
    let mut blue = setup_krang_state(&[], TimeOfDay::Day);
    add_altem_mages(&mut blue);
    enter_combat(&mut blue, CombatPhase::Attack);
    give_token(&mut blue, ManaColor::Blue);
    let mut undo = UndoStack::new();
    choose_altem_attack(&mut blue, &mut undo, AltemMagesManaScaling::Blue);
    assert_eq!(marked_mana_enhancement(&blue), Some(BasicManaColor::Blue));
    assert_eq!(blue.players[0].crystals.blue, 1);

    apply_action(&mut blue, &mut undo, &LegalAction::Undo);
    assert_no_mana_enhancement(&blue);
    assert_eq!(blue.players[0].pure_mana.len(), 1);

    // Red scaling.
    let mut red = setup_krang_state(&[], TimeOfDay::Day);
    add_altem_mages(&mut red);
    enter_combat(&mut red, CombatPhase::Attack);
    give_token(&mut red, ManaColor::Red);
    let mut undo = UndoStack::new();
    choose_altem_attack(&mut red, &mut undo, AltemMagesManaScaling::Red);
    assert_eq!(marked_mana_enhancement(&red), Some(BasicManaColor::Red));
    assert_eq!(red.players[0].crystals.red, 1);

    // Both (Blue + Red): Blue is first in plan order.
    let mut both = setup_krang_state(&[], TimeOfDay::Day);
    add_altem_mages(&mut both);
    enter_combat(&mut both, CombatPhase::Attack);
    give_token(&mut both, ManaColor::Blue);
    give_token(&mut both, ManaColor::Red);
    let mut undo = UndoStack::new();
    choose_altem_attack(&mut both, &mut undo, AltemMagesManaScaling::Both);
    assert_eq!(marked_mana_enhancement(&both), Some(BasicManaColor::Blue));
    assert_eq!(both.players[0].crystals.blue, 1);
    assert_eq!(both.players[0].crystals.red, 0);

    // Both paid with Gold (covering Blue) + Red token: Gold skipped, Red triggers.
    let mut gold_and_red = setup_krang_state(&[], TimeOfDay::Day);
    add_altem_mages(&mut gold_and_red);
    enter_combat(&mut gold_and_red, CombatPhase::Attack);
    give_token(&mut gold_and_red, ManaColor::Gold);
    give_token(&mut gold_and_red, ManaColor::Red);
    let mut undo = UndoStack::new();
    choose_altem_attack(&mut gold_and_red, &mut undo, AltemMagesManaScaling::Both);
    assert_eq!(
        marked_mana_enhancement(&gold_and_red),
        Some(BasicManaColor::Red)
    );
    assert_eq!(gold_and_red.players[0].crystals.red, 1);
    assert_eq!(gold_and_red.players[0].crystals.blue, 0);

    // Blue scaling paid with Gold -> no Mana Enhancement.
    let mut gold_only = setup_krang_state(&[], TimeOfDay::Day);
    add_altem_mages(&mut gold_only);
    enter_combat(&mut gold_only, CombatPhase::Attack);
    give_token(&mut gold_only, ManaColor::Gold);
    let mut undo = UndoStack::new();
    choose_altem_attack(&mut gold_only, &mut undo, AltemMagesManaScaling::Blue);
    assert_no_mana_enhancement(&gold_only);
}

// =============================================================================
// 8. Buy Spell (Mage Tower)
// =============================================================================

#[test]
fn buy_spell_mana_enhancement_and_gold_control() {
    let mut state = setup_krang_state(&[], TimeOfDay::Day);
    place_player_on_site(&mut state, SiteType::MageTower, None);
    state.players[0].flags.insert(PlayerFlags::IS_INTERACTING);
    state.players[0].influence_points = 7;
    state.offers.spells = vec![CardId::from(CARD_SNOWSTORM)];
    give_token(&mut state, ManaColor::Blue);
    let mut undo = UndoStack::new();
    apply_enumerated(&mut state, &mut undo, |a| {
        matches!(a, LegalAction::BuySpell { card_id, .. } if card_id.as_str() == CARD_SNOWSTORM)
    });
    assert_eq!(marked_mana_enhancement(&state), Some(BasicManaColor::Blue));
    assert_eq!(state.players[0].crystals.blue, 1);
    assert_eq!(state.players[0].deck.first(), Some(&CardId::from(CARD_SNOWSTORM)));

    // Gold control: paying for Blue spell with Gold token does not trigger Mana Enhancement.
    let mut gold = setup_krang_state(&[], TimeOfDay::Day);
    place_player_on_site(&mut gold, SiteType::MageTower, None);
    gold.players[0].flags.insert(PlayerFlags::IS_INTERACTING);
    gold.players[0].influence_points = 7;
    gold.offers.spells = vec![CardId::from(CARD_SNOWSTORM)];
    give_token(&mut gold, ManaColor::Gold);
    let mut undo = UndoStack::new();
    apply_enumerated(&mut gold, &mut undo, |a| {
        matches!(a, LegalAction::BuySpell { card_id, .. } if card_id.as_str() == CARD_SNOWSTORM)
    });
    assert_no_mana_enhancement(&gold);
}

// =============================================================================
// 9. Ancient Ruins Altar Tribute
// =============================================================================

#[test]
fn altar_tribute_skips_gold_and_triggers_first_basic_color() {
    // All-colors altar paid with [Gold, Green, Red, White] -> skips Gold, triggers Green.
    let mut state = setup_krang_state(&[], TimeOfDay::Day);
    place_player_on_site(&mut state, SiteType::AncientRuins, Some(ALTAR_ALL_COLORS));
    give_token(&mut state, ManaColor::Gold);
    give_token(&mut state, ManaColor::Green);
    give_token(&mut state, ManaColor::Red);
    give_token(&mut state, ManaColor::White);
    let mut undo = UndoStack::new();
    apply_action(
        &mut state,
        &mut undo,
        &LegalAction::AltarTribute {
            mana_sources: vec![
                ManaSourceInfo {
                    source_type: ManaSourceType::Token,
                    color: ManaColor::Gold,
                    die_id: None,
                },
                ManaSourceInfo {
                    source_type: ManaSourceType::Token,
                    color: ManaColor::Green,
                    die_id: None,
                },
                ManaSourceInfo {
                    source_type: ManaSourceType::Token,
                    color: ManaColor::Red,
                    die_id: None,
                },
                ManaSourceInfo {
                    source_type: ManaSourceType::Token,
                    color: ManaColor::White,
                    die_id: None,
                },
            ],
        },
    );
    assert_eq!(marked_mana_enhancement(&state), Some(BasicManaColor::Green));
    assert_eq!(state.players[0].crystals.green, 1);
    assert_eq!(state.players[0].crystals.red, 0);
    assert_eq!(state.players[0].crystals.white, 0);

    // Blue altar paid with 3 Gold tokens -> no Mana Enhancement.
    let mut gold = setup_krang_state(&[], TimeOfDay::Day);
    place_player_on_site(&mut gold, SiteType::AncientRuins, Some(ALTAR_BLUE));
    for _ in 0..3 {
        give_token(&mut gold, ManaColor::Gold);
    }
    let mut undo = UndoStack::new();
    apply_enumerated(&mut gold, &mut undo, |a| {
        matches!(a, LegalAction::AltarTribute { .. })
    });
    assert_no_mana_enhancement(&gold);
}

// =============================================================================
// 10. Seal Graveyard (Shades of Tezla) + Undo
// =============================================================================

#[test]
fn seal_graveyard_mana_enhancement_black_control_and_undo() {
    let mut state = setup_krang_state(&[], TimeOfDay::Day);
    place_player_on_site(&mut state, SiteType::Graveyard, None);
    let coord = HexCoord::new(5, 0);
    state.map.liberation_sites.insert(
        coord.key(),
        LiberationSite {
            coord,
            site_type: SiteType::Graveyard,
            is_liberated: true,
            liberated_by: Some(state.players[0].id.clone()),
            pending_spawns: Vec::new(),
            reward: None,
            reputation_bonus: 0,
            shield_on_liberate: false,
            requires_sealing: true,
            sealed_by: None,
        },
    );
    state.players[0].crystals.green = 1;
    let mut undo = UndoStack::new();
    apply_action(
        &mut state,
        &mut undo,
        &LegalAction::SealGraveyard {
            mana_source: ManaSourceInfo {
                source_type: ManaSourceType::Crystal,
                color: ManaColor::Green,
                die_id: None,
            },
        },
    );
    assert_eq!(marked_mana_enhancement(&state), Some(BasicManaColor::Green));
    assert_eq!(state.players[0].crystals.green, 1);
    assert_eq!(state.players[0].spent_crystals_this_turn.green, 1);

    apply_action(&mut state, &mut undo, &LegalAction::Undo);
    assert_eq!(marked_mana_enhancement(&state), None);
    assert!(
        !state.players[0]
            .skill_cooldowns
            .used_this_round
            .iter()
            .any(|s| s.as_str() == SKILL_KRANG_MANA_ENHANCEMENT)
    );
    assert_eq!(state.players[0].crystals.green, 1);
    assert_eq!(state.players[0].spent_crystals_this_turn.green, 0);
    assert!(state.map.liberation_sites[&coord.key()].sealed_by.is_none());

    // Black token control -> no Mana Enhancement.
    let mut black = setup_krang_state(&[], TimeOfDay::Day);
    place_player_on_site(&mut black, SiteType::Graveyard, None);
    black.map.liberation_sites.insert(
        coord.key(),
        LiberationSite {
            coord,
            site_type: SiteType::Graveyard,
            is_liberated: true,
            liberated_by: Some(black.players[0].id.clone()),
            pending_spawns: Vec::new(),
            reward: None,
            reputation_bonus: 0,
            shield_on_liberate: false,
            requires_sealing: true,
            sealed_by: None,
        },
    );
    give_token(&mut black, ManaColor::Black);
    let mut undo = UndoStack::new();
    apply_action(
        &mut black,
        &mut undo,
        &LegalAction::SealGraveyard {
            mana_source: ManaSourceInfo {
                source_type: ManaSourceType::Token,
                color: ManaColor::Black,
                die_id: None,
            },
        },
    );
    assert!(black.map.liberation_sites[&coord.key()].sealed_by.is_some());
    assert_no_mana_enhancement(&black);
}

// =============================================================================
// 11. Remove Magical Seal + Gold control + Undo
// =============================================================================

#[test]
fn remove_magical_seal_mana_enhancement_gold_control_and_undo() {
    // Red seal paid with Red token -> triggers Red, Undo restores cleanly.
    let mut state = setup_krang_state(&[], TimeOfDay::Day);
    state.magical_seals = vec![MagicalSeal {
        row: 1,
        threshold: LEVEL_THRESHOLDS[0],
        color: ManaColor::Red,
    }];
    give_token(&mut state, ManaColor::Red);
    let mut undo = UndoStack::new();
    apply_action(
        &mut state,
        &mut undo,
        &LegalAction::RemoveMagicalSeal {
            row: 1,
            mana_color: ManaColor::Red,
        },
    );
    assert!(state.magical_seals.is_empty());
    assert_eq!(marked_mana_enhancement(&state), Some(BasicManaColor::Red));
    assert_eq!(state.players[0].crystals.red, 1);

    apply_action(&mut state, &mut undo, &LegalAction::Undo);
    assert_eq!(state.magical_seals.len(), 1);
    assert_no_mana_enhancement(&state);
    assert_eq!(state.players[0].pure_mana.len(), 1);

    // Red seal paid with Gold token -> no Mana Enhancement.
    let mut gold = setup_krang_state(&[], TimeOfDay::Day);
    gold.magical_seals = vec![MagicalSeal {
        row: 1,
        threshold: LEVEL_THRESHOLDS[0],
        color: ManaColor::Red,
    }];
    give_token(&mut gold, ManaColor::Gold);
    let mut undo = UndoStack::new();
    apply_action(
        &mut gold,
        &mut undo,
        &LegalAction::RemoveMagicalSeal {
            row: 1,
            mana_color: ManaColor::Red,
        },
    );
    assert!(gold.magical_seals.is_empty());
    assert_no_mana_enhancement(&gold);
}

#[test]
fn pure_magic_powered_with_blue_crystal_defers_nested_green() {
    let mut state = setup_krang_state(&[CARD_PURE_MAGIC], TimeOfDay::Day);
    state.players[0].crystals.blue = 1;
    give_token(&mut state, ManaColor::Green);
    let mut undo = UndoStack::new();
    apply_action(
        &mut state,
        &mut undo,
        &LegalAction::PlayCardPowered {
            hand_index: 0,
            card_id: CardId::from(CARD_PURE_MAGIC),
            mana_color: Some(BasicManaColor::Blue),
        },
    );
    assert_eq!(marked_mana_enhancement(&state), Some(BasicManaColor::Blue));
    assert_eq!(state.players[0].crystals.blue, 1);
    assert_eq!(state.players[0].spent_crystals_this_turn.blue, 1);
    assert_eq!(state.players[0].crystals.green, 0);
}
