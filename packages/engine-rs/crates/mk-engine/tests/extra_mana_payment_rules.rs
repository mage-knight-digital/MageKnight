//! Rulebook and Q&A regression tests for effects that charge an extra mana
//! while resolving (#1319): Pure Magic, Mana Bolt, Blood of Ancients (basic),
//! Universal Power, Crystallize / Crystal Joy and Regenerate.
//!
//! Rulings: Mana A10 (crystals are pure mana at any time), Mana S3 (no gold
//! at night, no black by day), Mana S4/S5 (gold stands in for a basic color by
//! day), Mana S12 (a usable Source die pays any way you wish), Pure Magic S2,
//! Mana Bolt S1, Universal Power S4/S5, Regenerate S2.

use mk_engine::{
    action_pipeline::apply_legal_action, legal_actions::enumerate_legal_actions_with_undo,
    setup::create_solo_game, undo::UndoStack,
};
use mk_types::{
    enums::{BasicManaColor, CombatPhase, DeedCardType, Hero, ManaColor, RoundPhase, TimeOfDay},
    ids::{CardId, CombatInstanceId, EnemyId, SkillId, SourceDieId},
    legal_action::LegalAction,
    modifier::ModifierEffect,
    pending::{ActivePending, ChoiceResolution},
    state::{CombatEnemy, CombatState, Crystals, GameState, ManaToken, ManaTokenSource, SourceDie},
};
use mk_data::cards::{
    CARD_BLOOD_OF_ANCIENTS, CARD_BLOOD_RAGE, CARD_CRYSTALLIZE, CARD_GOLDYX_CRYSTAL_JOY,
    CARD_ICE_BOLT, CARD_MANA_BOLT, CARD_MARCH, CARD_PURE_MAGIC, CARD_RAGE, CARD_WOUND,
};
use mk_data::enemies::ENEMY_PROWLERS;
use mk_data::skills::{SKILL_GOLDYX_UNIVERSAL_POWER, SKILL_KRANG_REGENERATE};

const DIE_0: &str = "die_0";
const DIE_1: &str = "die_1";
const ENEMY_INST_0: &str = "enemy_0";

// =============================================================================
// Helpers
// =============================================================================

fn setup_state(hero: Hero, hand: &[&str]) -> GameState {
    let mut state = create_solo_game(42, hero);
    state.round_phase = RoundPhase::PlayerTurns;
    state.time_of_day = TimeOfDay::Day;
    state.source.dice.clear();
    state.players[0].pure_mana.clear();
    state.players[0].crystals = Crystals::default();
    state.players[0].hand = hand.iter().map(|id| CardId::from(*id)).collect();
    state
}

fn setup_with_skill(hero: Hero, skill: &str, hand: &[&str]) -> GameState {
    let mut state = setup_state(hero, hand);
    state.players[0].skills.push(SkillId::from(skill));
    state
}

fn give_token(state: &mut GameState, color: ManaColor) {
    state.players[0].pure_mana.push(ManaToken {
        color,
        source: ManaTokenSource::Effect,
        cannot_power_spells: false,
    });
}

fn add_die(state: &mut GameState, color: ManaColor, is_depleted: bool) {
    add_die_with_id(state, DIE_0, color, is_depleted);
}

fn add_die_with_id(state: &mut GameState, id: &str, color: ManaColor, is_depleted: bool) {
    state.source.dice.push(SourceDie {
        id: SourceDieId::from(id),
        color,
        is_depleted,
        taken_by_player_id: None,
    });
}

fn die_taken(state: &GameState) -> bool {
    state.source.dice[0].taken_by_player_id.is_some()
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

fn legal_actions(state: &GameState) -> Vec<LegalAction> {
    enumerate_legal_actions_with_undo(state, 0, &UndoStack::new()).actions
}

fn apply_action(state: &mut GameState, undo: &mut UndoStack, action: LegalAction) {
    let legal = enumerate_legal_actions_with_undo(state, 0, undo);
    assert!(
        legal.actions.contains(&action),
        "{action:?} not in {:?}",
        legal.actions
    );
    apply_legal_action(state, undo, 0, &action, legal.epoch).unwrap();
}

fn play_basic(card: &str, hand_index: usize) -> LegalAction {
    LegalAction::PlayCardBasic {
        hand_index,
        card_id: CardId::from(card),
    }
}

fn play_powered_blue(card: &str, hand_index: usize) -> LegalAction {
    LegalAction::PlayCardPowered {
        hand_index,
        card_id: CardId::from(card),
        mana_color: Some(BasicManaColor::Blue),
    }
}

fn use_skill(skill: &str) -> LegalAction {
    LegalAction::UseSkill {
        skill_id: SkillId::from(skill),
    }
}

fn resolve_choice(state: &mut GameState, undo: &mut UndoStack, choice_index: usize) {
    apply_action(state, undo, LegalAction::ResolveChoice { choice_index });
}

fn pending_resolution(state: &GameState) -> &ChoiceResolution {
    match &state.players[0].pending.active {
        Some(ActivePending::Choice(choice)) => &choice.resolution,
        other => panic!("expected a pending choice, got {other:?}"),
    }
}

// =============================================================================
// Pure Magic
// =============================================================================

#[test]
fn pure_magic_basic_not_playable_without_mana() {
    let state = setup_state(Hero::Arythea, &[CARD_PURE_MAGIC, CARD_MARCH]);
    assert!(
        !legal_actions(&state).contains(&play_basic(CARD_PURE_MAGIC, 0)),
        "Pure Magic S2: the basic effect requires paying a basic-color mana"
    );
}

#[test]
fn pure_magic_basic_pays_with_a_crystal() {
    let mut state = setup_state(Hero::Arythea, &[CARD_PURE_MAGIC, CARD_MARCH]);
    state.players[0].crystals.green = 1;
    let mut undo = UndoStack::new();

    apply_action(&mut state, &mut undo, play_basic(CARD_PURE_MAGIC, 0));

    assert_eq!(state.players[0].crystals.green, 0);
    assert_eq!(state.players[0].move_points, 4);
}

#[test]
fn pure_magic_basic_pays_with_a_source_die() {
    let mut state = setup_state(Hero::Arythea, &[CARD_PURE_MAGIC, CARD_MARCH]);
    add_die(&mut state, ManaColor::White, false);
    let mut undo = UndoStack::new();

    apply_action(&mut state, &mut undo, play_basic(CARD_PURE_MAGIC, 0));

    assert!(die_taken(&state));
    assert_eq!(state.players[0].influence_points, 4);
}

#[test]
fn pure_magic_powered_needs_a_second_mana_after_the_blue() {
    let mut state = setup_state(Hero::Arythea, &[CARD_PURE_MAGIC, CARD_MARCH]);
    give_token(&mut state, ManaColor::Blue);
    assert!(
        !legal_actions(&state).contains(&play_powered_blue(CARD_PURE_MAGIC, 0)),
        "Pure Magic S2: the blue powering mana can't also pay the extra mana"
    );

    state.players[0].crystals.white = 1;
    let mut undo = UndoStack::new();
    apply_action(&mut state, &mut undo, play_powered_blue(CARD_PURE_MAGIC, 0));

    assert!(state.players[0].pure_mana.is_empty());
    assert_eq!(state.players[0].crystals.white, 0);
    assert_eq!(state.players[0].influence_points, 7);
}

#[test]
fn pure_magic_rejects_gold_at_night() {
    let mut state = setup_state(Hero::Arythea, &[CARD_PURE_MAGIC, CARD_MARCH]);
    state.time_of_day = TimeOfDay::Night;
    give_token(&mut state, ManaColor::Gold);
    assert!(!legal_actions(&state).contains(&play_basic(CARD_PURE_MAGIC, 0)));

    state.time_of_day = TimeOfDay::Day;
    assert!(legal_actions(&state).contains(&play_basic(CARD_PURE_MAGIC, 0)));
}

// =============================================================================
// Mana Bolt
// =============================================================================

#[test]
fn mana_bolt_not_castable_with_only_its_blue_mana() {
    let mut state = setup_state(Hero::Arythea, &[CARD_MANA_BOLT, CARD_MARCH]);
    enter_combat(&mut state, CombatPhase::Attack);
    give_token(&mut state, ManaColor::Blue);
    assert!(
        !legal_actions(&state).contains(&play_basic(CARD_MANA_BOLT, 0)),
        "Mana Bolt S1: the blue casting mana can't also pay the second mana"
    );
}

#[test]
fn mana_bolt_pays_with_a_blue_die_and_a_red_crystal() {
    let mut state = setup_state(Hero::Arythea, &[CARD_MANA_BOLT, CARD_MARCH]);
    enter_combat(&mut state, CombatPhase::Attack);
    add_die(&mut state, ManaColor::Blue, false);
    state.players[0].crystals.red = 1;
    let mut undo = UndoStack::new();

    apply_action(&mut state, &mut undo, play_basic(CARD_MANA_BOLT, 0));

    assert!(die_taken(&state));
    assert_eq!(state.players[0].crystals.red, 0);
    let attack = &state.players[0].combat_accumulator.attack;
    assert_eq!(attack.normal, 7);
    assert_eq!(attack.normal_elements.cold_fire, 7);
}

#[test]
fn mana_bolt_pays_with_two_blue_crystals() {
    let mut state = setup_state(Hero::Arythea, &[CARD_MANA_BOLT, CARD_MARCH]);
    enter_combat(&mut state, CombatPhase::Attack);
    state.players[0].crystals.blue = 2;
    let mut undo = UndoStack::new();

    apply_action(&mut state, &mut undo, play_basic(CARD_MANA_BOLT, 0));

    assert_eq!(state.players[0].crystals.blue, 0);
    assert_eq!(
        state.players[0]
            .combat_accumulator
            .attack
            .normal_elements
            .ice,
        8
    );
}

#[test]
fn mana_thunderbolt_needs_a_basic_mana_beyond_its_blue_and_black() {
    let mut state = setup_state(Hero::Arythea, &[CARD_MANA_BOLT, CARD_MARCH]);
    state.time_of_day = TimeOfDay::Night;
    enter_combat(&mut state, CombatPhase::Attack);
    give_token(&mut state, ManaColor::Blue);
    add_die_with_id(&mut state, DIE_0, ManaColor::Black, false);
    add_die_with_id(&mut state, DIE_1, ManaColor::Red, false);
    // The black die uses the one-die allowance, so the red die can't pay the third mana.
    assert!(
        !legal_actions(&state).contains(&play_powered_blue(CARD_MANA_BOLT, 0)),
        "Mana Bolt S1: Mana Thunderbolt needs blue, black and a basic-color mana"
    );

    state.players[0].crystals.red = 1;
    let mut undo = UndoStack::new();
    apply_action(&mut state, &mut undo, play_powered_blue(CARD_MANA_BOLT, 0));

    assert!(state.players[0].pure_mana.is_empty());
    assert!(
        state.source.dice[0].taken_by_player_id.is_some(),
        "black die paid"
    );
    assert!(
        state.source.dice[1].taken_by_player_id.is_none(),
        "red die untouched"
    );
    assert_eq!(state.players[0].crystals.red, 0);
    let attack = &state.players[0].combat_accumulator.attack;
    assert_eq!(attack.normal, 10);
    assert_eq!(attack.normal_elements.cold_fire, 10);
}

// =============================================================================
// Blood of Ancients (basic)
// =============================================================================

fn setup_blood(offer: &[&str]) -> GameState {
    let mut state = setup_state(Hero::Arythea, &[CARD_BLOOD_OF_ANCIENTS, CARD_MARCH]);
    state.offers.advanced_actions = offer.iter().map(|id| CardId::from(*id)).collect();
    state.decks.advanced_action_deck = vec![CardId::from(CARD_RAGE)];
    state
}

fn hand_contains(state: &GameState, card: &str) -> bool {
    state.players[0].hand.iter().any(|c| c.as_str() == card)
}

#[test]
fn blood_of_ancients_basic_pays_with_a_source_die() {
    let mut state = setup_blood(&[CARD_ICE_BOLT]);
    add_die(&mut state, ManaColor::Blue, false);
    let mut undo = UndoStack::new();

    apply_action(&mut state, &mut undo, play_basic(CARD_BLOOD_OF_ANCIENTS, 0));

    assert!(die_taken(&state));
    assert!(hand_contains(&state, CARD_WOUND));
    assert!(hand_contains(&state, CARD_ICE_BOLT));
}

#[test]
fn blood_of_ancients_basic_pays_gold_as_any_color_by_day() {
    let mut state = setup_blood(&[CARD_BLOOD_RAGE, CARD_ICE_BOLT]);
    give_token(&mut state, ManaColor::Gold);
    let mut undo = UndoStack::new();

    apply_action(&mut state, &mut undo, play_basic(CARD_BLOOD_OF_ANCIENTS, 0));
    let ChoiceResolution::BloodBasicManaSelect { mana_options } = pending_resolution(&state) else {
        panic!("expected a Blood of Ancients mana choice");
    };
    let colors: Vec<_> = mana_options
        .iter()
        .map(|(source, color)| (source.color, *color))
        .collect();
    assert_eq!(
        colors,
        vec![
            (ManaColor::Gold, BasicManaColor::Red),
            (ManaColor::Gold, BasicManaColor::Blue)
        ]
    );

    resolve_choice(&mut state, &mut undo, 1);

    assert!(state.players[0].pure_mana.is_empty());
    assert!(hand_contains(&state, CARD_ICE_BOLT));
}

#[test]
fn blood_of_ancients_basic_not_playable_with_gold_at_night_or_unmatched_mana() {
    let mut state = setup_blood(&[CARD_ICE_BOLT]);
    state.time_of_day = TimeOfDay::Night;
    give_token(&mut state, ManaColor::Gold);
    assert!(!legal_actions(&state).contains(&play_basic(CARD_BLOOD_OF_ANCIENTS, 0)));

    // A red crystal can't buy the only (blue) Advanced Action.
    state.players[0].pure_mana.clear();
    state.players[0].crystals.red = 1;
    assert!(!legal_actions(&state).contains(&play_basic(CARD_BLOOD_OF_ANCIENTS, 0)));
}

// =============================================================================
// Universal Power
// =============================================================================

fn sideways_value(state: &GameState, card_type: DeedCardType, color: BasicManaColor) -> u32 {
    mk_engine::card_play::get_effective_sideways_value(state, 0, false, card_type, Some(color))
}

/// Universal Power with `color`: +4 for a matching Basic Action, +3 otherwise.
fn assert_universal_power_matches(state: &GameState, color: BasicManaColor, other: BasicManaColor) {
    assert_eq!(sideways_value(state, DeedCardType::BasicAction, color), 4);
    assert_eq!(sideways_value(state, DeedCardType::BasicAction, other), 3);
}

fn universal_power_bonuses(state: &GameState) -> Vec<u32> {
    state
        .active_modifiers
        .iter()
        .filter_map(|modifier| match &modifier.effect {
            ModifierEffect::SidewaysValue { new_value, .. } => Some(*new_value),
            _ => None,
        })
        .collect()
}

#[test]
fn universal_power_offers_every_basic_color_for_gold_by_day() {
    let mut state = setup_with_skill(Hero::Goldyx, SKILL_GOLDYX_UNIVERSAL_POWER, &[CARD_MARCH]);
    give_token(&mut state, ManaColor::Gold);
    let mut undo = UndoStack::new();

    apply_action(&mut state, &mut undo, use_skill(SKILL_GOLDYX_UNIVERSAL_POWER));
    let ChoiceResolution::UniversalPowerMana { available_colors } = pending_resolution(&state)
    else {
        panic!("expected a Universal Power color choice");
    };
    assert_eq!(
        *available_colors,
        vec![
            ManaColor::Red,
            ManaColor::Blue,
            ManaColor::Green,
            ManaColor::White
        ]
    );

    // Choose Green: the gold token stands in for green mana.
    resolve_choice(&mut state, &mut undo, 2);
    assert!(state.players[0].pure_mana.is_empty());
    assert_universal_power_matches(&state, BasicManaColor::Green, BasicManaColor::Red);
}

#[test]
fn universal_power_pays_with_a_crystal() {
    let mut state = setup_with_skill(Hero::Goldyx, SKILL_GOLDYX_UNIVERSAL_POWER, &[CARD_MARCH]);
    state.players[0].crystals.green = 1;
    let mut undo = UndoStack::new();

    apply_action(&mut state, &mut undo, use_skill(SKILL_GOLDYX_UNIVERSAL_POWER));

    assert_eq!(state.players[0].crystals.green, 0);
    assert_universal_power_matches(&state, BasicManaColor::Green, BasicManaColor::Red);
}

#[test]
fn universal_power_rejects_depleted_dice() {
    let mut state = setup_with_skill(Hero::Goldyx, SKILL_GOLDYX_UNIVERSAL_POWER, &[CARD_MARCH]);
    state.time_of_day = TimeOfDay::Night;
    add_die(&mut state, ManaColor::Green, true);
    assert!(
        !legal_actions(&state).contains(&use_skill(SKILL_GOLDYX_UNIVERSAL_POWER)),
        "Universal Power S4: depleted dice can't be used"
    );

    state.source.dice[0].is_depleted = false;
    let mut undo = UndoStack::new();
    apply_action(&mut state, &mut undo, use_skill(SKILL_GOLDYX_UNIVERSAL_POWER));
    assert!(die_taken(&state));
}

#[test]
fn universal_power_black_at_night_gives_only_plus_three() {
    let mut state = setup_with_skill(Hero::Goldyx, SKILL_GOLDYX_UNIVERSAL_POWER, &[CARD_MARCH]);
    give_token(&mut state, ManaColor::Black);
    assert!(!legal_actions(&state).contains(&use_skill(SKILL_GOLDYX_UNIVERSAL_POWER)));

    state.time_of_day = TimeOfDay::Night;
    let mut undo = UndoStack::new();
    apply_action(&mut state, &mut undo, use_skill(SKILL_GOLDYX_UNIVERSAL_POWER));

    assert!(state.players[0].pure_mana.is_empty());
    assert_eq!(universal_power_bonuses(&state), vec![3]);
    let spell_value = mk_engine::card_play::get_effective_sideways_value(
        &state,
        0,
        false,
        DeedCardType::Spell,
        Some(BasicManaColor::Blue),
    );
    assert_eq!(
        spell_value, 3,
        "Universal Power S5: black gives +3 even on a Spell"
    );
}

// =============================================================================
// Crystallize / Crystal Joy
// =============================================================================

#[test]
fn crystal_joy_basic_turns_a_gold_die_into_a_chosen_crystal_by_day() {
    let mut state = setup_state(Hero::Goldyx, &[CARD_GOLDYX_CRYSTAL_JOY, CARD_MARCH]);
    add_die(&mut state, ManaColor::Gold, false);
    let mut undo = UndoStack::new();

    apply_action(&mut state, &mut undo, play_basic(CARD_GOLDYX_CRYSTAL_JOY, 0));
    assert!(matches!(
        pending_resolution(&state),
        ChoiceResolution::CrystallizeConsume
    ));
    // Options follow basic color order: red, blue, green, white.
    resolve_choice(&mut state, &mut undo, 0);

    assert!(die_taken(&state));
    assert_eq!(
        state.players[0].crystals,
        Crystals {
            red: 1,
            ..Crystals::default()
        }
    );
}

#[test]
fn crystallize_basic_not_playable_with_gold_at_night_or_only_a_crystal() {
    let mut state = setup_state(Hero::Arythea, &[CARD_CRYSTALLIZE, CARD_MARCH]);
    state.time_of_day = TimeOfDay::Night;
    give_token(&mut state, ManaColor::Gold);
    assert!(!legal_actions(&state).contains(&play_basic(CARD_CRYSTALLIZE, 0)));

    state.players[0].pure_mana.clear();
    state.players[0].crystals.red = 1;
    assert!(
        !legal_actions(&state).contains(&play_basic(CARD_CRYSTALLIZE, 0)),
        "a crystal can't be crystallized into itself"
    );
}

// =============================================================================
// Regenerate
// =============================================================================

fn setup_regenerate() -> GameState {
    let mut state = setup_with_skill(Hero::Krang, SKILL_KRANG_REGENERATE, &[CARD_WOUND]);
    state.players[0].deck = vec![CardId::from(CARD_MARCH)];
    state
}

#[test]
fn regenerate_counts_gold_by_day_as_red_for_the_draw() {
    let mut state = setup_regenerate();
    give_token(&mut state, ManaColor::Gold);
    let mut undo = UndoStack::new();

    apply_action(&mut state, &mut undo, use_skill(SKILL_KRANG_REGENERATE));

    assert!(state.players[0].pure_mana.is_empty());
    assert!(!hand_contains(&state, CARD_WOUND));
    assert!(
        hand_contains(&state, CARD_MARCH),
        "gold used as red should trigger Krang's red-mana draw"
    );
}

#[test]
fn regenerate_pays_with_a_gold_die_by_day_and_rejects_it_depleted_at_night() {
    let mut state = setup_regenerate();
    state.time_of_day = TimeOfDay::Night;
    add_die(&mut state, ManaColor::Gold, true);
    assert!(!legal_actions(&state).contains(&use_skill(SKILL_KRANG_REGENERATE)));

    state.time_of_day = TimeOfDay::Day;
    state.source.dice[0].is_depleted = false;
    let mut undo = UndoStack::new();
    apply_action(&mut state, &mut undo, use_skill(SKILL_KRANG_REGENERATE));

    assert!(die_taken(&state));
    assert!(!hand_contains(&state, CARD_WOUND));
    assert!(
        hand_contains(&state, CARD_MARCH),
        "a gold die used as red should trigger Krang's red-mana draw"
    );
}

#[test]
fn regenerate_rejects_gold_at_night_and_black_by_day() {
    let mut state = setup_regenerate();
    state.time_of_day = TimeOfDay::Night;
    give_token(&mut state, ManaColor::Gold);
    assert!(!legal_actions(&state).contains(&use_skill(SKILL_KRANG_REGENERATE)));

    state.players[0].pure_mana.clear();
    give_token(&mut state, ManaColor::Black);
    state.time_of_day = TimeOfDay::Day;
    assert!(!legal_actions(&state).contains(&use_skill(SKILL_KRANG_REGENERATE)));

    // Regenerate S2: black is allowed at night.
    state.time_of_day = TimeOfDay::Night;
    let mut undo = UndoStack::new();
    apply_action(&mut state, &mut undo, use_skill(SKILL_KRANG_REGENERATE));
    assert!(state.players[0].pure_mana.is_empty());
    assert!(!hand_contains(&state, CARD_WOUND));
    assert!(!hand_contains(&state, CARD_MARCH), "black is not red: no draw");
}
