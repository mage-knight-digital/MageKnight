//! Rulebook and Q&A regression tests for Magic Talent (#1315).

use mk_engine::{
    action_pipeline::apply_legal_action,
    client_state::to_client_state,
    effect_queue::{resolve_pending_choice, EffectQueue},
    legal_actions::enumerate_legal_actions_with_undo,
    setup::{create_solo_game, create_two_player_game},
    undo::UndoStack,
};
use mk_types::{
    effect::CardEffect,
    enums::{
        BasicManaColor, CombatPhase, Hero, ManaColor, RoundPhase, TimeOfDay, UnitState,
    },
    events::GameEvent,
    ids::{
        CardId, CombatInstanceId, EnemyId, ModifierId, SkillId, SourceDieId, UnitId,
        UnitInstanceId,
    },
    legal_action::LegalAction,
    modifier::{ActiveModifier, ModifierDuration, ModifierEffect, ModifierScope, ModifierSource, RuleOverride},
    pending::{
        ActivePending, ChoiceResolution, ContinuationEntry, EffectMode, MagicTalentSpellEntry,
        PendingChoice,
    },
    state::{
        CombatEnemy, CombatState, GameState, ManaToken, ManaTokenSource, PlayerFlags, PlayerUnit,
        SourceDie, StoredManaDie,
    },
};

const MAGIC_TALENT: &str = "magic_talent";
const CONCENTRATION: &str = "concentration";
const TRAINING: &str = "training";
const DETERMINATION: &str = "determination";
const MARCH: &str = "march";
const PROMISE: &str = "promise";
const RAGE: &str = "rage";
const WOUND: &str = "wound";
const RUBY_RING: &str = "ruby_ring";
const MIND_READ: &str = "mind_read";
const WHIRLWIND: &str = "whirlwind";
const MANA_BOLT: &str = "mana_bolt";
const MANA_CLAIM: &str = "mana_claim";
const OFFERING: &str = "offering";
const WINGS_OF_WIND: &str = "wings_of_wind";
const UNDERGROUND_TRAVEL: &str = "underground_travel";
const MIST_FORM: &str = "mist_form";
const FIREBALL: &str = "fireball";
const TREMOR: &str = "tremor";
const SNOWSTORM: &str = "snowstorm";
const RESTORATION: &str = "restoration";
const ENERGY_FLOW: &str = "energy_flow";
const CURE: &str = "cure";
const PEASANTS: &str = "peasants";
const UNIT_INST_0: &str = "unit_inst_0";
const DIE_0: &str = "die_0";
const DIE_1: &str = "die_1";
const ENEMY_INST_0: &str = "enemy_0";
const PROWLERS: &str = "prowlers";
const MOD_RULE: &str = "test_rule_override";
const KRANG_MANA_ENHANCEMENT: &str = "krang_mana_enhancement";

fn setup_state(hand: &[&str], spells: &[&str]) -> GameState {
    let mut state = create_solo_game(42, Hero::Arythea);
    state.round_phase = RoundPhase::PlayerTurns;
    state.source.dice.clear();
    state.players[0].hand = hand.iter().map(|id| CardId::from(*id)).collect();
    state.offers.spells = spells.iter().map(|id| CardId::from(*id)).collect();
    state.decks.spell_deck = vec![CardId::from(RESTORATION)];
    state
}

fn give_token(state: &mut GameState, color: ManaColor) {
    state.players[0].pure_mana.push(ManaToken {
        color,
        source: ManaTokenSource::Effect,
        cannot_power_spells: false,
    });
}

fn give_restricted_token(state: &mut GameState, color: ManaColor) {
    state.players[0].pure_mana.push(ManaToken {
        color,
        source: ManaTokenSource::Effect,
        cannot_power_spells: true,
    });
}

fn add_die(state: &mut GameState, id: &str, color: ManaColor, is_depleted: bool) {
    state.source.dice.push(SourceDie {
        id: SourceDieId::from(id),
        color,
        is_depleted,
        taken_by_player_id: None,
    });
}

fn add_mana_steal_die(state: &mut GameState, id: &str, color: BasicManaColor) {
    let player_id = state.players[0].id.clone();
    state.source.dice.push(SourceDie {
        id: SourceDieId::from(id),
        color: ManaColor::from(color),
        is_depleted: false,
        taken_by_player_id: Some(player_id),
    });
    state.players[0].tactic_state.stored_mana_die = Some(StoredManaDie {
        die_id: SourceDieId::from(id),
        color: ManaColor::from(color),
    });
    state.players[0].tactic_state.mana_steal_used_this_turn = false;
}

fn enter_test_combat(state: &mut GameState, phase: CombatPhase, night_mana_rules: bool) {
    state.combat = Some(Box::new(CombatState {
        phase,
        night_mana_rules,
        enemies: vec![CombatEnemy {
            instance_id: CombatInstanceId::from(ENEMY_INST_0),
            enemy_id: EnemyId::from(PROWLERS),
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

fn push_rule_override(state: &mut GameState, rule: RuleOverride) {
    let player_id = state.players[0].id.clone();
    state.active_modifiers.push(ActiveModifier {
        id: ModifierId::from(MOD_RULE),
        source: ModifierSource::Card {
            card_id: CardId::from(MAGIC_TALENT),
            player_id: player_id.clone(),
        },
        duration: ModifierDuration::Turn,
        scope: ModifierScope::SelfScope,
        effect: ModifierEffect::RuleOverride { rule },
        created_at_round: 1,
        created_by_player_id: player_id,
    });
}

fn has_play_basic(state: &GameState, hand_index: usize) -> bool {
    let undo = UndoStack::new();
    enumerate_legal_actions_with_undo(state, 0, &undo)
        .actions
        .contains(&LegalAction::PlayCardBasic {
            hand_index,
            card_id: CardId::from(MAGIC_TALENT),
        })
}

fn has_play_powered(state: &GameState, hand_index: usize) -> bool {
    let undo = UndoStack::new();
    enumerate_legal_actions_with_undo(state, 0, &undo)
        .actions
        .contains(&LegalAction::PlayCardPowered {
            hand_index,
            card_id: CardId::from(MAGIC_TALENT),
            mana_color: Some(BasicManaColor::Blue),
        })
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

// =============================================================================
// Basic effect tests
// =============================================================================

#[test]
fn magic_talent_basic_not_playable_without_matching_color_or_mana() {
    let state = setup_state(&[MAGIC_TALENT, MARCH], &[MIND_READ]);
    assert!(
        !has_play_basic(&state, 0),
        "Magic Talent basic must not be playable with unmatched hand card (Green March vs White Mind Read) and zero mana"
    );
}

#[test]
fn magic_talent_basic_rejects_artifacts_and_wounds_as_discards() {
    let mut state = setup_state(&[MAGIC_TALENT, RUBY_RING, WOUND], &[MIND_READ, UNDERGROUND_TRAVEL]);
    give_token(&mut state, ManaColor::White);
    give_token(&mut state, ManaColor::Green);
    assert!(
        !has_play_basic(&state, 0),
        "Artifacts and wounds have no color and cannot be discarded for Magic Talent basic (S3/O4)"
    );
}

#[test]
fn magic_talent_basic_requires_matching_color_spell() {
    let mut state = setup_state(&[MAGIC_TALENT, MARCH], &[MIND_READ]);
    give_token(&mut state, ManaColor::White);
    give_token(&mut state, ManaColor::Green);
    assert!(
        !has_play_basic(&state, 0),
        "Green March does not match White Mind Read"
    );

    state.offers.spells.push(CardId::from(UNDERGROUND_TRAVEL));
    assert!(has_play_basic(&state, 0));

    let mut undo = UndoStack::new();
    apply_action(
        &mut state,
        &mut undo,
        LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(MAGIC_TALENT),
        },
    );
    assert!(state.players[0].hand.is_empty());
    assert_eq!(state.players[0].discard, vec![CardId::from(MARCH)]);
    assert!(state.players[0]
        .flags
        .contains(PlayerFlags::DISCARDED_CARD_THIS_TURN));
    assert_eq!(state.players[0].move_points, 3);
    // Green token paid for Underground Travel; White token untouched.
    assert_eq!(state.players[0].pure_mana.len(), 1);
    assert_eq!(state.players[0].pure_mana[0].color, ManaColor::White);
    // Spell stays in the Spells offer.
    assert!(state
        .offers
        .spells
        .iter()
        .any(|id| id.as_str() == UNDERGROUND_TRAVEL));
}

#[test]
fn magic_talent_basic_allows_spell_in_hand_as_discard() {
    let mut state = setup_state(&[MAGIC_TALENT, CURE], &[MIND_READ]);
    state.players[0].crystals.white = 1;
    assert!(has_play_basic(&state, 0));

    let mut undo = UndoStack::new();
    apply_action(
        &mut state,
        &mut undo,
        LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(MAGIC_TALENT),
        },
    );
    // Auto-discarded White spell Cure, auto-paid White crystal, paused on MindReadColorSelect.
    assert_eq!(state.players[0].discard, vec![CardId::from(CURE)]);
    assert_eq!(state.players[0].crystals.white, 0);
    assert!(matches!(
        state.players[0].pending.active,
        Some(ActivePending::Choice(PendingChoice {
            resolution: ChoiceResolution::MindReadColorSelect { .. },
            ..
        }))
    ));
    apply_action(&mut state, &mut undo, LegalAction::ResolveChoice { choice_index: 0 });
    assert_eq!(state.players[0].crystals.red, 1);
    assert!(state.offers.spells.iter().any(|id| id.as_str() == MIND_READ));
}

#[test]
fn magic_talent_basic_allows_second_copy_of_magic_talent_as_discard() {
    let mut state = setup_state(&[MAGIC_TALENT, MAGIC_TALENT], &[MIST_FORM]);
    give_token(&mut state, ManaColor::Blue);
    assert!(has_play_basic(&state, 0));

    let mut undo = UndoStack::new();
    apply_action(
        &mut state,
        &mut undo,
        LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(MAGIC_TALENT),
        },
    );
    assert!(state.players[0].hand.is_empty());
    assert_eq!(state.players[0].discard, vec![CardId::from(MAGIC_TALENT)]);
    assert!(state.players[0].pure_mana.is_empty());
    assert_eq!(state.players[0].move_points, 4);
    assert!(state.offers.spells.iter().any(|id| id.as_str() == MIST_FORM));
}

#[test]
fn magic_talent_basic_requires_legal_spell_mana_payment() {
    // No mana
    let state = setup_state(&[MAGIC_TALENT, PROMISE], &[MIND_READ]);
    assert!(!has_play_basic(&state, 0));

    // Wrong color mana
    let mut wrong_color = setup_state(&[MAGIC_TALENT, PROMISE], &[MIND_READ]);
    give_token(&mut wrong_color, ManaColor::Red);
    assert!(!has_play_basic(&wrong_color, 0));

    // Gold token at Night (forbidden for spells without AllowGoldAtNight)
    let mut night_gold = setup_state(&[MAGIC_TALENT, PROMISE], &[MIND_READ]);
    night_gold.time_of_day = TimeOfDay::Night;
    give_token(&mut night_gold, ManaColor::Gold);
    assert!(!has_play_basic(&night_gold, 0));

    // Gold token in Day Dungeon (night mana rules forbid gold)
    let mut dungeon_gold = setup_state(&[MAGIC_TALENT, PROMISE], &[MIND_READ]);
    enter_test_combat(&mut dungeon_gold, CombatPhase::RangedSiege, true);
    give_token(&mut dungeon_gold, ManaColor::Gold);
    assert!(!has_play_basic(&dungeon_gold, 0));

    // Depleted White die
    let mut depleted = setup_state(&[MAGIC_TALENT, PROMISE], &[MIND_READ]);
    add_die(&mut depleted, DIE_0, ManaColor::White, true);
    assert!(!has_play_basic(&depleted, 0));

    // Usable White Source die
    let mut with_die = setup_state(&[MAGIC_TALENT, PROMISE], &[MIND_READ]);
    add_die(&mut with_die, DIE_0, ManaColor::White, false);
    assert!(has_play_basic(&with_die, 0));
    let mut undo = UndoStack::new();
    apply_action(
        &mut with_die,
        &mut undo,
        LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(MAGIC_TALENT),
        },
    );
    assert!(with_die.players[0]
        .flags
        .contains(PlayerFlags::USED_MANA_FROM_SOURCE));
    assert_eq!(with_die.players[0].discard, vec![CardId::from(PROMISE)]);

    // Gold Source die during Day
    let mut day_gold_die = setup_state(&[MAGIC_TALENT, PROMISE], &[MIND_READ]);
    add_die(&mut day_gold_die, DIE_0, ManaColor::Gold, false);
    assert!(has_play_basic(&day_gold_die, 0));
    let mut undo = UndoStack::new();
    apply_action(
        &mut day_gold_die,
        &mut undo,
        LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(MAGIC_TALENT),
        },
    );
    assert!(day_gold_die.players[0]
        .flags
        .contains(PlayerFlags::USED_MANA_FROM_SOURCE));
}

#[test]
fn magic_talent_basic_multiple_payment_sources_presents_mana_source_select() {
    let mut state = setup_state(&[MAGIC_TALENT, PROMISE], &[MIND_READ]);
    give_token(&mut state, ManaColor::White);
    state.players[0].crystals.white = 1;

    let mut undo = UndoStack::new();
    apply_action(
        &mut state,
        &mut undo,
        LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(MAGIC_TALENT),
        },
    );

    assert_eq!(state.players[0].discard, vec![CardId::from(PROMISE)]);
    assert!(matches!(
        state.players[0].pending.active,
        Some(ActivePending::Choice(PendingChoice {
            resolution: ChoiceResolution::ManaSourceSelect { basic: true, ref payments, .. },
            ..
        })) if payments.len() == 2
    ));

    // Index 1 = White crystal (preserves White token)
    apply_action(&mut state, &mut undo, LegalAction::ResolveChoice { choice_index: 1 });
    assert_eq!(state.players[0].crystals.white, 0);
    assert_eq!(state.players[0].pure_mana.len(), 1);
    assert!(matches!(
        state.players[0].pending.active,
        Some(ActivePending::Choice(PendingChoice {
            resolution: ChoiceResolution::MindReadColorSelect { .. },
            ..
        }))
    ));
    apply_action(&mut state, &mut undo, LegalAction::ResolveChoice { choice_index: 0 });
    assert_eq!(state.players[0].crystals.red, 1);
    assert!(state.offers.spells.iter().any(|id| id.as_str() == MIND_READ));
}

#[test]
fn magic_talent_basic_multiple_discards_prompts_privately_and_filters_by_color() {
    let mut state = create_two_player_game(42, Hero::Arythea, Hero::Tovak);
    state.round_phase = RoundPhase::PlayerTurns;
    state.source.dice.clear();
    state.players[0].hand = [MAGIC_TALENT, PROMISE, MARCH, RAGE]
        .into_iter()
        .map(CardId::from)
        .collect();
    state.offers.spells = [MIND_READ, WINGS_OF_WIND, UNDERGROUND_TRAVEL]
        .into_iter()
        .map(CardId::from)
        .collect();
    give_token(&mut state, ManaColor::White);
    give_token(&mut state, ManaColor::Green);
    give_token(&mut state, ManaColor::Red);

    let mut undo = UndoStack::new();
    apply_action(
        &mut state,
        &mut undo,
        LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(MAGIC_TALENT),
        },
    );

    // Only Promise (index 0) and March (index 1) have matching castable spells; Rage (index 2) is excluded.
    let Some(ActivePending::Choice(choice)) = &state.players[0].pending.active else {
        panic!("expected MagicTalentDiscardSelect");
    };
    let ChoiceResolution::MagicTalentDiscardSelect {
        eligible_hand_indices,
    } = &choice.resolution
    else {
        panic!("expected MagicTalentDiscardSelect, got {:?}", choice.resolution);
    };
    assert_eq!(eligible_hand_indices, &[0, 1]);

    // Owner sees card names; opponent's options are redacted.
    let owner_view = to_client_state(&state, &state.players[0].id);
    let owner_pending = owner_view.players[0].pending.as_ref().unwrap();
    assert_eq!(owner_pending.label, "Choose a card to discard");
    assert_eq!(owner_pending.options, vec!["Discard Promise", "Discard March"]);

    let opponent_view = to_client_state(&state, &state.players[1].id);
    assert!(opponent_view.players[0]
        .pending
        .as_ref()
        .unwrap()
        .options
        .is_empty());

    // Choosing index 0 (Promise) emits a private-safe broadcast event and shows ONLY White spells.
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let result = apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ResolveChoice { choice_index: 0 },
        legal.epoch,
    )
    .unwrap();
    let broadcast_desc = result
        .events
        .iter()
        .find_map(|ev| match ev {
            GameEvent::ChoiceResolved {
                chosen_description, ..
            } => chosen_description.as_deref(),
            _ => None,
        })
        .unwrap();
    assert_eq!(broadcast_desc, "Discard a card");
    assert!(!broadcast_desc.contains("Promise"));

    assert_eq!(state.players[0].discard, vec![CardId::from(PROMISE)]);
    let Some(ActivePending::Choice(spell_choice)) = &state.players[0].pending.active else {
        panic!("expected MagicTalentSpellSelect");
    };
    let ChoiceResolution::MagicTalentSpellSelect { spell_entries } = &spell_choice.resolution
    else {
        panic!("expected MagicTalentSpellSelect, got {:?}", spell_choice.resolution);
    };
    assert_eq!(spell_entries.len(), 2);
    assert_eq!(spell_entries[0].spell_id.as_str(), MIND_READ);
    assert_eq!(spell_entries[1].spell_id.as_str(), WINGS_OF_WIND);
}

#[test]
fn magic_talent_basic_blocks_combat_spells_outside_combat() {
    let mut state = setup_state(&[MAGIC_TALENT, RAGE], &[FIREBALL]);
    give_token(&mut state, ManaColor::Red);
    assert!(
        !has_play_basic(&state, 0),
        "Combat spell Fireball must not be castable outside Combat (O5/S5)"
    );

    enter_test_combat(&mut state, CombatPhase::RangedSiege, false);
    assert!(has_play_basic(&state, 0));

    let mut undo = UndoStack::new();
    apply_action(
        &mut state,
        &mut undo,
        LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(MAGIC_TALENT),
        },
    );
    assert_eq!(state.players[0].discard, vec![CardId::from(RAGE)]);
    assert!(state.players[0].pure_mana.is_empty());
    assert_eq!(state.players[0].combat_accumulator.attack.ranged, 5);
    assert!(state.offers.spells.iter().any(|id| id.as_str() == FIREBALL));
}

#[test]
fn magic_talent_basic_blocks_healing_spells_during_combat() {
    // 1. Restoration (Green Healing) blocked in every combat phase, including AssignDamage.
    for phase in [
        CombatPhase::RangedSiege,
        CombatPhase::Block,
        CombatPhase::Attack,
        CombatPhase::AssignDamage,
    ] {
        let mut state = setup_state(&[MAGIC_TALENT, MARCH], &[RESTORATION]);
        give_token(&mut state, ManaColor::Green);
        enter_test_combat(&mut state, phase, false);
        assert!(
            !has_play_basic(&state, 0),
            "Restoration (Healing) must not be castable in combat phase {phase:?} (S5)"
        );
    }

    // Outside combat, Restoration IS castable.
    let mut outside = setup_state(&[MAGIC_TALENT, MARCH], &[RESTORATION]);
    give_token(&mut outside, ManaColor::Green);
    assert!(has_play_basic(&outside, 0));

    // 2. Energy Flow (Green Healing) with spent unit: allowed outside combat, blocked in combat.
    let mut ef = setup_state(&[MAGIC_TALENT, MARCH], &[ENERGY_FLOW]);
    give_token(&mut ef, ManaColor::Green);
    ef.players[0].units.push(PlayerUnit {
        instance_id: UnitInstanceId::from(UNIT_INST_0),
        unit_id: UnitId::from(PEASANTS),
        level: 1,
        state: UnitState::Spent,
        wounded: false,
        poisoned: false,
        used_resistance_this_combat: false,
        used_ability_indices: Vec::new(),
        mana_token: None,
    });
    assert!(has_play_basic(&ef, 0));
    enter_test_combat(&mut ef, CombatPhase::Attack, false);
    assert!(!has_play_basic(&ef, 0));

    // 3. Cure basic (White Healing) with wound in hand: allowed outside combat, blocked in combat.
    let mut cure = setup_state(&[MAGIC_TALENT, PROMISE, WOUND], &[CURE]);
    give_token(&mut cure, ManaColor::White);
    assert!(has_play_basic(&cure, 0));
    enter_test_combat(&mut cure, CombatPhase::Block, false);
    assert!(!has_play_basic(&cure, 0));
}

#[test]
fn magic_talent_basic_casts_powered_spell_at_night_and_blocks_in_day() {
    // During Day with Red + Black tokens: only Fireball basic is offered (auto-casts Basic).
    let mut day = setup_state(&[MAGIC_TALENT, RAGE], &[FIREBALL]);
    enter_test_combat(&mut day, CombatPhase::RangedSiege, false);
    give_token(&mut day, ManaColor::Red);
    give_token(&mut day, ManaColor::Black);
    let mut undo = UndoStack::new();
    apply_action(
        &mut day,
        &mut undo,
        LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(MAGIC_TALENT),
        },
    );
    assert!(!day.players[0].pending.has_active());
    assert_eq!(day.players[0].combat_accumulator.attack.ranged, 5);
    assert_eq!(day.players[0].combat_accumulator.attack.siege, 0);

    // During Night with Red + Black tokens: both Fireball Basic and Powered are offered.
    let mut night = setup_state(&[MAGIC_TALENT, RAGE], &[FIREBALL]);
    night.time_of_day = TimeOfDay::Night;
    enter_test_combat(&mut night, CombatPhase::RangedSiege, false);
    give_token(&mut night, ManaColor::Red);
    give_token(&mut night, ManaColor::Black);
    let mut undo = UndoStack::new();
    apply_action(
        &mut night,
        &mut undo,
        LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(MAGIC_TALENT),
        },
    );
    let Some(ActivePending::Choice(choice)) = &night.players[0].pending.active else {
        panic!("expected MagicTalentSpellSelect with basic & powered options");
    };
    let ChoiceResolution::MagicTalentSpellSelect { spell_entries } = &choice.resolution else {
        panic!("expected MagicTalentSpellSelect");
    };
    assert_eq!(spell_entries.len(), 2);
    assert_eq!(spell_entries[0].mode, EffectMode::Basic);
    assert_eq!(spell_entries[1].mode, EffectMode::Powered);

    let owner = to_client_state(&night, &night.players[0].id);
    assert_eq!(
        owner.players[0].pending.as_ref().unwrap().options,
        vec!["Cast fireball", "Cast fireball (powered)"]
    );

    // Choose Powered (index 1): spends Red + Black, takes wound, gains Siege Fire 8, Fireball stays in offer.
    apply_action(&mut night, &mut undo, LegalAction::ResolveChoice { choice_index: 1 });
    assert!(night.players[0].pure_mana.is_empty());
    assert_eq!(night.players[0].combat_accumulator.attack.siege, 8);
    assert!(night.players[0].hand.iter().any(|c| c.as_str() == WOUND));
    assert!(night.offers.spells.iter().any(|s| s.as_str() == FIREBALL));
}

#[test]
fn magic_talent_basic_cure_powered_disease_playable_in_combat_at_night() {
    let mut state = setup_state(&[MAGIC_TALENT, PROMISE, WOUND], &[CURE]);
    state.time_of_day = TimeOfDay::Night;
    enter_test_combat(&mut state, CombatPhase::Block, false);
    give_token(&mut state, ManaColor::White);
    give_token(&mut state, ManaColor::Black);

    // Cure basic is Healing (blocked in combat), but Cure powered (Disease) is Combat (allowed at night).
    assert!(has_play_basic(&state, 0));
    let mut undo = UndoStack::new();
    apply_action(
        &mut state,
        &mut undo,
        LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(MAGIC_TALENT),
        },
    );
    // Auto-selects Disease (the only castable mode), spending White + Black and leaving Cure in offer.
    assert!(state.players[0].pure_mana.is_empty());
    assert!(state.players[0].discard.iter().any(|c| c.as_str() == PROMISE));
    assert!(state.offers.spells.iter().any(|s| s.as_str() == CURE));
}

#[test]
fn magic_talent_basic_respects_cannot_power_spells_for_powered_cast() {
    let mut state = setup_state(&[MAGIC_TALENT, RAGE], &[FIREBALL]);
    state.time_of_day = TimeOfDay::Night;
    enter_test_combat(&mut state, CombatPhase::RangedSiege, false);
    give_restricted_token(&mut state, ManaColor::Red);
    give_token(&mut state, ManaColor::Black);

    let mut undo = UndoStack::new();
    apply_action(
        &mut state,
        &mut undo,
        LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(MAGIC_TALENT),
        },
    );
    // Restricted token can pay Basic Fireball but NOT Powered Fireball -> auto-casts Basic.
    assert!(!state.players[0].pending.has_active());
    assert_eq!(state.players[0].combat_accumulator.attack.ranged, 5);
    assert_eq!(state.players[0].combat_accumulator.attack.siege, 0);
    assert_eq!(state.players[0].pure_mana.len(), 1);
    assert_eq!(state.players[0].pure_mana[0].color, ManaColor::Black);
}

#[test]
fn magic_talent_basic_preserves_continuation_across_all_pending_steps() {
    let mut state = setup_state(&[PROMISE, MARCH], &[MIND_READ, WINGS_OF_WIND, UNDERGROUND_TRAVEL]);
    give_token(&mut state, ManaColor::White);
    state.players[0].crystals.white = 1; // 2 White payment sources -> ManaSourceSelect
    give_token(&mut state, ManaColor::Green);

    let mut queue = EffectQueue::new();
    queue.push(CardEffect::MagicTalentBasic, Some(CardId::from(MAGIC_TALENT)));
    queue.push(CardEffect::GainMove { amount: 3 }, Some(CardId::from(MARCH)));
    let mut undo = UndoStack::new();
    let result = queue.drain_with_undo(&mut state, 0, Some(&mut undo));
    let mk_engine::effect_queue::DrainResult::NeedsChoice {
        options,
        continuation,
        resolution,
    } = result
    else {
        panic!("expected NeedsChoice for discard selection");
    };
    state.players[0].pending.active = Some(ActivePending::Choice(PendingChoice {
        card_id: Some(CardId::from(MAGIC_TALENT)),
        skill_id: None,
        unit_instance_id: None,
        options,
        continuation: continuation
            .into_iter()
            .map(|e| ContinuationEntry {
                effect: e.effect,
                source_card_id: e.source_card_id,
            })
            .collect(),
        movement_bonus_applied: false,
        resolution,
    }));

    // 1. Choose Promise (0) -> moves to MagicTalentSpellSelect
    apply_action(&mut state, &mut undo, LegalAction::ResolveChoice { choice_index: 0 });
    assert_eq!(state.players[0].move_points, 0);
    // 2. Choose Mind Read (0) -> moves to ManaSourceSelect (token vs crystal)
    apply_action(&mut state, &mut undo, LegalAction::ResolveChoice { choice_index: 0 });
    assert_eq!(state.players[0].move_points, 0);
    // 3. Choose White token (0) -> moves to MindReadColorSelect
    apply_action(&mut state, &mut undo, LegalAction::ResolveChoice { choice_index: 0 });
    assert_eq!(state.players[0].move_points, 0);
    // 4. Choose Red crystal (0) -> completes and runs continuation GainMove(3)
    apply_action(&mut state, &mut undo, LegalAction::ResolveChoice { choice_index: 0 });
    assert!(!state.players[0].pending.has_active());
    assert_eq!(state.players[0].crystals.red, 1);
    assert_eq!(state.players[0].move_points, 3);
}

// =============================================================================
// Powered effect tests
// =============================================================================

#[test]
fn magic_talent_powered_accepts_crystal_source_die_mana_steal_and_day_gold() {
    // 1. Matching crystal (A10)
    let mut with_crystal = setup_state(&[MAGIC_TALENT], &[FIREBALL]);
    give_token(&mut with_crystal, ManaColor::Blue);
    with_crystal.players[0].crystals.red = 1;
    assert!(has_play_powered(&with_crystal, 0));
    let mut undo = UndoStack::new();
    apply_action(
        &mut with_crystal,
        &mut undo,
        LegalAction::PlayCardPowered {
            hand_index: 0,
            card_id: CardId::from(MAGIC_TALENT),
            mana_color: Some(BasicManaColor::Blue),
        },
    );
    assert_eq!(with_crystal.players[0].crystals.red, 0);
    assert_eq!(with_crystal.players[0].spent_crystals_this_turn.red, 1);
    assert_eq!(with_crystal.players[0].discard, vec![CardId::from(FIREBALL)]);
    assert!(!with_crystal.offers.spells.iter().any(|id| id.as_str() == FIREBALL));

    // 2. Usable shared Source die (S12)
    let mut with_die = setup_state(&[MAGIC_TALENT], &[FIREBALL]);
    give_token(&mut with_die, ManaColor::Blue);
    add_die(&mut with_die, DIE_0, ManaColor::Red, false);
    assert!(has_play_powered(&with_die, 0));
    let mut undo = UndoStack::new();
    apply_action(
        &mut with_die,
        &mut undo,
        LegalAction::PlayCardPowered {
            hand_index: 0,
            card_id: CardId::from(MAGIC_TALENT),
            mana_color: Some(BasicManaColor::Blue),
        },
    );
    assert!(with_die.players[0]
        .flags
        .contains(PlayerFlags::USED_MANA_FROM_SOURCE));
    assert_eq!(with_die.players[0].discard, vec![CardId::from(FIREBALL)]);

    // 3. Mana Steal reserved die (even when shared Source die was already used)
    let mut with_mana_steal = setup_state(&[MAGIC_TALENT], &[FIREBALL]);
    give_token(&mut with_mana_steal, ManaColor::Blue);
    with_mana_steal.players[0]
        .flags
        .insert(PlayerFlags::USED_MANA_FROM_SOURCE);
    add_mana_steal_die(&mut with_mana_steal, DIE_0, BasicManaColor::Red);
    assert!(has_play_powered(&with_mana_steal, 0));
    let mut undo = UndoStack::new();
    apply_action(
        &mut with_mana_steal,
        &mut undo,
        LegalAction::PlayCardPowered {
            hand_index: 0,
            card_id: CardId::from(MAGIC_TALENT),
            mana_color: Some(BasicManaColor::Blue),
        },
    );
    assert!(with_mana_steal.players[0].tactic_state.mana_steal_used_this_turn);
    assert_eq!(with_mana_steal.players[0].discard, vec![CardId::from(FIREBALL)]);

    // 4. Gold token during Day (S4)
    let mut with_gold_token = setup_state(&[MAGIC_TALENT], &[FIREBALL]);
    give_token(&mut with_gold_token, ManaColor::Blue);
    give_token(&mut with_gold_token, ManaColor::Gold);
    assert!(has_play_powered(&with_gold_token, 0));
    let mut undo = UndoStack::new();
    apply_action(
        &mut with_gold_token,
        &mut undo,
        LegalAction::PlayCardPowered {
            hand_index: 0,
            card_id: CardId::from(MAGIC_TALENT),
            mana_color: Some(BasicManaColor::Blue),
        },
    );
    // Blue token automatically chosen to power Magic Talent so Gold token pays for Red Fireball.
    assert!(with_gold_token.players[0].pure_mana.is_empty());
    assert_eq!(with_gold_token.players[0].discard, vec![CardId::from(FIREBALL)]);

    // 5. Gold Source die during Day (S4 + S12)
    let mut with_gold_die = setup_state(&[MAGIC_TALENT], &[FIREBALL]);
    give_token(&mut with_gold_die, ManaColor::Blue);
    add_die(&mut with_gold_die, DIE_0, ManaColor::Gold, false);
    assert!(has_play_powered(&with_gold_die, 0));
    let mut undo = UndoStack::new();
    apply_action(
        &mut with_gold_die,
        &mut undo,
        LegalAction::PlayCardPowered {
            hand_index: 0,
            card_id: CardId::from(MAGIC_TALENT),
            mana_color: Some(BasicManaColor::Blue),
        },
    );
    assert!(with_gold_die.players[0]
        .flags
        .contains(PlayerFlags::USED_MANA_FROM_SOURCE));
    assert_eq!(with_gold_die.players[0].discard, vec![CardId::from(FIREBALL)]);
}

#[test]
fn magic_talent_powered_rejects_gold_at_night_and_dungeon_unless_overridden() {
    let mut night = setup_state(&[MAGIC_TALENT], &[FIREBALL]);
    night.time_of_day = TimeOfDay::Night;
    give_token(&mut night, ManaColor::Blue);
    give_token(&mut night, ManaColor::Gold);
    assert!(!has_play_powered(&night, 0));

    let mut dungeon = setup_state(&[MAGIC_TALENT], &[FIREBALL]);
    enter_test_combat(&mut dungeon, CombatPhase::RangedSiege, true);
    give_token(&mut dungeon, ManaColor::Blue);
    give_token(&mut dungeon, ManaColor::Gold);
    assert!(!has_play_powered(&dungeon, 0));

    // AllowGoldAtNight re-enables gold as the second mana at night.
    push_rule_override(&mut night, RuleOverride::AllowGoldAtNight);
    assert!(has_play_powered(&night, 0));
}

#[test]
fn magic_talent_powered_requires_second_mana_after_powering_cost() {
    // Single Blue crystal cannot pay both Magic Talent's Blue cost and Snowstorm's Blue cost.
    let mut single_blue = setup_state(&[MAGIC_TALENT], &[SNOWSTORM]);
    single_blue.players[0].crystals.blue = 1;
    assert!(!has_play_powered(&single_blue, 0));

    // Two shared Source dice with only 1 shared die allowance cannot pay both costs.
    let mut one_die_budget = setup_state(&[MAGIC_TALENT], &[FIREBALL]);
    add_die(&mut one_die_budget, DIE_0, ManaColor::Blue, false);
    add_die(&mut one_die_budget, DIE_1, ManaColor::Red, false);
    assert!(!has_play_powered(&one_die_budget, 0));

    // With ExtraSourceDie (budget = 2), both dice can be spent.
    push_rule_override(&mut one_die_budget, RuleOverride::ExtraSourceDie);
    assert!(has_play_powered(&one_die_budget, 0));
    let mut undo = UndoStack::new();
    apply_action(
        &mut one_die_budget,
        &mut undo,
        LegalAction::PlayCardPowered {
            hand_index: 0,
            card_id: CardId::from(MAGIC_TALENT),
            mana_color: Some(BasicManaColor::Blue),
        },
    );
    assert_eq!(one_die_budget.players[0].used_die_ids.len(), 2);
    assert_eq!(one_die_budget.players[0].discard, vec![CardId::from(FIREBALL)]);

    // Blue crystal + Gold token at Day with Red Fireball: must auto-spend Blue crystal to power
    // Magic Talent so Gold token pays for Red Fireball (not waste Gold on Blue and stall).
    let mut crystal_plus_gold = setup_state(&[MAGIC_TALENT], &[FIREBALL]);
    crystal_plus_gold.players[0].crystals.blue = 1;
    give_token(&mut crystal_plus_gold, ManaColor::Gold);
    assert!(has_play_powered(&crystal_plus_gold, 0));
    let mut undo = UndoStack::new();
    apply_action(
        &mut crystal_plus_gold,
        &mut undo,
        LegalAction::PlayCardPowered {
            hand_index: 0,
            card_id: CardId::from(MAGIC_TALENT),
            mana_color: Some(BasicManaColor::Blue),
        },
    );
    assert_eq!(crystal_plus_gold.players[0].crystals.blue, 0);
    assert!(crystal_plus_gold.players[0].pure_mana.is_empty());
    assert_eq!(crystal_plus_gold.players[0].discard, vec![CardId::from(FIREBALL)]);
}

#[test]
fn magic_talent_powered_card_boost_needs_only_second_mana() {
    let mut state = setup_state(&[CONCENTRATION, MAGIC_TALENT], &[FIREBALL]);
    give_token(&mut state, ManaColor::Green); // Pays Concentration powered (CardBoost)
    state.players[0].crystals.red = 1; // No Blue mana at all; CardBoost powers Magic Talent for free.
    let mut undo = UndoStack::new();
    apply_action(
        &mut state,
        &mut undo,
        LegalAction::PlayCardPowered {
            hand_index: 0,
            card_id: CardId::from(CONCENTRATION),
            mana_color: Some(BasicManaColor::Green),
        },
    );
    assert!(state.players[0].pure_mana.is_empty());
    assert_eq!(state.players[0].crystals.red, 0);
    assert_eq!(state.players[0].discard, vec![CardId::from(FIREBALL)]);
}

#[test]
fn magic_talent_powered_mana_enhancement_claims_first_spent_color_consistently() {
    // 1. Blue powering token + Red gain token: Blue was spent first, so Mana Enhancement
    //    must mark Blue on BOTH the single-spell auto path and the multi-spell choice path.
    for (spells, needs_choice) in [(&[FIREBALL][..], false), (&[FIREBALL, TREMOR][..], true)] {
        let mut state = setup_state(&[MAGIC_TALENT], spells);
        state.players[0].hero = Hero::Krang;
        state.players[0].skills = vec![SkillId::from(KRANG_MANA_ENHANCEMENT)];
        give_token(&mut state, ManaColor::Blue);
        give_token(&mut state, ManaColor::Red);

        let mut undo = UndoStack::new();
        apply_action(
            &mut state,
            &mut undo,
            LegalAction::PlayCardPowered {
                hand_index: 0,
                card_id: CardId::from(MAGIC_TALENT),
                mana_color: Some(BasicManaColor::Blue),
            },
        );
        if needs_choice {
            apply_action(&mut state, &mut undo, LegalAction::ResolveChoice { choice_index: 0 });
        }

        assert_eq!(
            state.interactive_skill_center.iter().find_map(|p| match p.payload {
                mk_types::state::InteractiveSkillPayload::ManaEnhancement { marked_color } => {
                    Some(marked_color)
                }
                _ => None,
            }),
            Some(BasicManaColor::Blue),
            "powering Blue mana was spent before gain Red mana (spells={spells:?})"
        );
        assert_eq!(state.players[0].crystals.blue, 1);
        assert_eq!(state.players[0].crystals.red, 0);
        assert_eq!(state.players[0].discard, vec![CardId::from(FIREBALL)]);
    }

    // 2. Gold powering token + Red gain token: Gold does not trigger Mana Enhancement,
    //    so Red triggers it consistently on BOTH single-spell and multi-spell paths.
    for (spells, needs_choice) in [(&[FIREBALL][..], false), (&[FIREBALL, TREMOR][..], true)] {
        let mut state = setup_state(&[MAGIC_TALENT], spells);
        state.players[0].hero = Hero::Krang;
        state.players[0].skills = vec![SkillId::from(KRANG_MANA_ENHANCEMENT)];
        give_token(&mut state, ManaColor::Gold);
        give_token(&mut state, ManaColor::Red);

        let mut undo = UndoStack::new();
        apply_action(
            &mut state,
            &mut undo,
            LegalAction::PlayCardPowered {
                hand_index: 0,
                card_id: CardId::from(MAGIC_TALENT),
                mana_color: Some(BasicManaColor::Blue),
            },
        );
        if needs_choice {
            apply_action(&mut state, &mut undo, LegalAction::ResolveChoice { choice_index: 0 });
        }

        assert_eq!(
            state.interactive_skill_center.iter().find_map(|p| match p.payload {
                mk_types::state::InteractiveSkillPayload::ManaEnhancement { marked_color } => {
                    Some(marked_color)
                }
                _ => None,
            }),
            Some(BasicManaColor::Red),
            "Gold powering mana does not trigger Mana Enhancement, so gain Red mana triggers it (spells={spells:?})"
        );
        assert_eq!(state.players[0].crystals.red, 1);
        assert_eq!(state.players[0].crystals.blue, 0);
        assert_eq!(state.players[0].discard, vec![CardId::from(FIREBALL)]);
    }
}

#[test]
fn magic_talent_stale_pending_choices_fail_without_mutating_state() {
    // 1. Stale MagicTalentDiscardSelect (hand card replaced by colorless wound) leaves full state unchanged.
    let mut discard_state = setup_state(&[WOUND], &[MIND_READ]);
    give_token(&mut discard_state, ManaColor::White);
    discard_state.players[0].pending.active = Some(ActivePending::Choice(PendingChoice {
        card_id: Some(CardId::from(MAGIC_TALENT)),
        skill_id: None,
        unit_instance_id: None,
        options: vec![CardEffect::Noop],
        continuation: vec![ContinuationEntry {
            effect: CardEffect::GainMove { amount: 2 },
            source_card_id: Some(CardId::from(MARCH)),
        }],
        movement_bonus_applied: false,
        resolution: ChoiceResolution::MagicTalentDiscardSelect {
            eligible_hand_indices: vec![0],
        },
    }));
    let discard_before = serde_json::to_value(&discard_state).unwrap();
    assert!(resolve_pending_choice(&mut discard_state, 0, 0).is_err());
    assert_eq!(serde_json::to_value(&discard_state).unwrap(), discard_before);

    // 2. Stale MagicTalentSpellSelect with no mana leaves complete state (pending, resources, continuation) unchanged.
    let mut spell_state = setup_state(&[], &[MIND_READ]);
    spell_state.players[0].pending.active = Some(ActivePending::Choice(PendingChoice {
        card_id: Some(CardId::from(MAGIC_TALENT)),
        skill_id: None,
        unit_instance_id: None,
        options: vec![CardEffect::Noop],
        continuation: vec![ContinuationEntry {
            effect: CardEffect::GainMove { amount: 2 },
            source_card_id: Some(CardId::from(MARCH)),
        }],
        movement_bonus_applied: false,
        resolution: ChoiceResolution::MagicTalentSpellSelect {
            spell_entries: vec![MagicTalentSpellEntry {
                offer_index: 0,
                spell_id: CardId::from(MIND_READ),
                spell_color: BasicManaColor::White,
                mode: EffectMode::Basic,
            }],
        },
    }));
    let spell_before = serde_json::to_value(&spell_state).unwrap();
    assert!(resolve_pending_choice(&mut spell_state, 0, 0).is_err());
    assert_eq!(serde_json::to_value(&spell_state).unwrap(), spell_before);

    // 3. Stale MagicTalentGainSelect with no mana leaves complete state (pending, offer, discard, continuation) unchanged.
    let mut gain_state = setup_state(&[], &[FIREBALL]);
    gain_state.players[0].pending.active = Some(ActivePending::Choice(PendingChoice {
        card_id: Some(CardId::from(MAGIC_TALENT)),
        skill_id: None,
        unit_instance_id: None,
        options: vec![CardEffect::Noop],
        continuation: vec![ContinuationEntry {
            effect: CardEffect::GainMove { amount: 2 },
            source_card_id: Some(CardId::from(MARCH)),
        }],
        movement_bonus_applied: false,
        resolution: ChoiceResolution::MagicTalentGainSelect {
            gain_entries: vec![(0, CardId::from(FIREBALL), BasicManaColor::Red)],
        },
    }));
    let gain_before = serde_json::to_value(&gain_state).unwrap();
    assert!(resolve_pending_choice(&mut gain_state, 0, 0).is_err());
    assert_eq!(serde_json::to_value(&gain_state).unwrap(), gain_before);
}

#[test]
fn magic_talent_basic_enforces_tornado_attack_phase_restriction() {
    // At Night with White + Black tokens, Whirlwind basic is allowed in RangedSiege & Block,
    // while powered Whirlwind (Tornado: defeat enemy) must be restricted to Attack phase.
    for phase in [CombatPhase::RangedSiege, CombatPhase::Block] {
        let mut state = setup_state(&[MAGIC_TALENT, PROMISE], &[WHIRLWIND]);
        state.time_of_day = TimeOfDay::Night;
        enter_test_combat(&mut state, phase, false);
        give_token(&mut state, ManaColor::White);
        give_token(&mut state, ManaColor::Black);

        assert!(has_play_basic(&state, 0));
        let mut undo = UndoStack::new();
        apply_action(
            &mut state,
            &mut undo,
            LegalAction::PlayCardBasic {
                hand_index: 0,
                card_id: CardId::from(MAGIC_TALENT),
            },
        );
        // Tornado must NOT be offered outside Attack, so basic Whirlwind auto-resolves
        // (spending only White token, skipping enemy attack without defeating it).
        assert!(!state.players[0].pending.has_active());
        assert_eq!(state.players[0].pure_mana.len(), 1);
        assert_eq!(state.players[0].pure_mana[0].color, ManaColor::Black);
        let enemy = &state.combat.as_ref().unwrap().enemies[0];
        assert!(!enemy.is_defeated);
        assert!(state.active_modifiers.iter().any(|m| {
            matches!(m.effect, ModifierEffect::EnemySkipAttack)
                && matches!(&m.scope, ModifierScope::OneEnemy { enemy_id } if enemy_id == ENEMY_INST_0)
        }));
    }

    // In Attack phase, both basic Whirlwind and powered Whirlwind (Tornado) are offered.
    let mut attack_state = setup_state(&[MAGIC_TALENT, PROMISE], &[WHIRLWIND]);
    attack_state.time_of_day = TimeOfDay::Night;
    enter_test_combat(&mut attack_state, CombatPhase::Attack, false);
    give_token(&mut attack_state, ManaColor::White);
    give_token(&mut attack_state, ManaColor::Black);

    let mut undo = UndoStack::new();
    apply_action(
        &mut attack_state,
        &mut undo,
        LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(MAGIC_TALENT),
        },
    );
    match &attack_state.players[0].pending.active {
        Some(ActivePending::Choice(PendingChoice {
            resolution: ChoiceResolution::MagicTalentSpellSelect { spell_entries },
            ..
        })) => {
            assert_eq!(spell_entries.len(), 2);
            assert_eq!(spell_entries[0].mode, EffectMode::Basic);
            assert_eq!(spell_entries[1].mode, EffectMode::Powered);
        }
        other => panic!("Expected MagicTalentSpellSelect in Attack phase, got {other:?}"),
    }
    // Choose Tornado (index 1): spends White + Black and defeats the enemy.
    apply_action(&mut attack_state, &mut undo, LegalAction::ResolveChoice { choice_index: 1 });
    assert!(attack_state.players[0].pure_mana.is_empty());
    assert!(attack_state.combat.as_ref().unwrap().enemies[0].is_defeated);
}

#[test]
fn magic_talent_basic_checks_post_payment_resolvability() {
    // 1. Mana Bolt with ONLY 1 Blue token: spending it leaves 0 tokens for Mana Bolt -> not playable.
    let mut one_blue = setup_state(&[MAGIC_TALENT, DETERMINATION], &[MANA_BOLT]);
    enter_test_combat(&mut one_blue, CombatPhase::RangedSiege, false);
    give_token(&mut one_blue, ManaColor::Blue);
    assert!(!has_play_basic(&one_blue, 0));

    // 2. Mana Bolt with Blue crystal + Blue token: either can cast it, since the other pays
    //    Mana Bolt's second mana (#1319), so the cast asks for its source, then the remaining
    //    Blue mana pays for Ice Attack 8.
    let mut crystal_and_token = setup_state(&[MAGIC_TALENT, DETERMINATION], &[MANA_BOLT]);
    enter_test_combat(&mut crystal_and_token, CombatPhase::RangedSiege, false);
    crystal_and_token.players[0].crystals.blue = 1;
    give_token(&mut crystal_and_token, ManaColor::Blue);
    assert!(has_play_basic(&crystal_and_token, 0));
    let mut undo = UndoStack::new();
    apply_action(
        &mut crystal_and_token,
        &mut undo,
        LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(MAGIC_TALENT),
        },
    );
    assert!(matches!(
        &crystal_and_token.players[0].pending.active,
        Some(ActivePending::Choice(PendingChoice {
            resolution: ChoiceResolution::ManaSourceSelect { .. },
            options,
            ..
        })) if options.len() == 2
    ));
    apply_action(
        &mut crystal_and_token,
        &mut undo,
        LegalAction::ResolveChoice { choice_index: 0 },
    );
    assert!(!crystal_and_token.players[0].pending.has_active());
    assert_eq!(crystal_and_token.players[0].crystals.blue, 0);
    assert!(crystal_and_token.players[0].pure_mana.is_empty());
    assert_eq!(crystal_and_token.players[0].combat_accumulator.attack.normal, 8);
    assert_eq!(
        crystal_and_token.players[0].combat_accumulator.attack.normal_elements.ice,
        8
    );

    // 3. Mana Claim with ONLY 1 basic Blue Source die: spending it leaves no basic die in Source.
    let mut sole_die = setup_state(&[MAGIC_TALENT, DETERMINATION], &[MANA_CLAIM]);
    add_die(&mut sole_die, DIE_0, ManaColor::Blue, false);
    assert!(!has_play_basic(&sole_die, 0));

    // Adding a Blue token keeps the Blue Source die unclaimed so Mana Claim is castable.
    give_token(&mut sole_die, ManaColor::Blue);
    assert!(has_play_basic(&sole_die, 0));
    let mut undo = UndoStack::new();
    apply_action(
        &mut sole_die,
        &mut undo,
        LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(MAGIC_TALENT),
        },
    );
    assert!(sole_die.players[0].pure_mana.is_empty());
    assert!(matches!(
        sole_die.players[0].pending.active,
        Some(ActivePending::Choice(PendingChoice {
            resolution: ChoiceResolution::ManaClaimModeSelect { .. },
            ..
        }))
    ));

    // 4. Sacrifice (Offering powered) at Night in Attack: with 1 Red + 1 Green crystal + Black token,
    //    spending the Red crystal destroys the sole pair, so powered Sacrifice is omitted (only Offering basic runs).
    let mut sacrifice_unpayable = setup_state(&[MAGIC_TALENT, RAGE], &[OFFERING]);
    sacrifice_unpayable.time_of_day = TimeOfDay::Night;
    enter_test_combat(&mut sacrifice_unpayable, CombatPhase::Attack, false);
    sacrifice_unpayable.players[0].crystals.red = 1;
    sacrifice_unpayable.players[0].crystals.green = 1;
    give_token(&mut sacrifice_unpayable, ManaColor::Black);
    let mut undo = UndoStack::new();
    apply_action(
        &mut sacrifice_unpayable,
        &mut undo,
        LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(MAGIC_TALENT),
        },
    );
    // Only Offering basic was castable: spends Red crystal, gains Red crystal back, leaves Black token.
    assert!(!sacrifice_unpayable.players[0].pending.has_active());
    assert_eq!(sacrifice_unpayable.players[0].crystals.red, 1);
    assert_eq!(sacrifice_unpayable.players[0].crystals.green, 1);
    assert_eq!(sacrifice_unpayable.players[0].pure_mana.len(), 1);
    assert_eq!(sacrifice_unpayable.players[0].pure_mana[0].color, ManaColor::Black);

    // Adding a Red token makes powered Sacrifice payable via [Red token, Black token] (omitting Red crystal).
    let mut sacrifice_payable = setup_state(&[MAGIC_TALENT, RAGE], &[OFFERING]);
    sacrifice_payable.time_of_day = TimeOfDay::Night;
    enter_test_combat(&mut sacrifice_payable, CombatPhase::Attack, false);
    sacrifice_payable.players[0].crystals.red = 1;
    sacrifice_payable.players[0].crystals.green = 1;
    give_token(&mut sacrifice_payable, ManaColor::Red);
    give_token(&mut sacrifice_payable, ManaColor::Black);
    let mut undo = UndoStack::new();
    apply_action(
        &mut sacrifice_payable,
        &mut undo,
        LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(MAGIC_TALENT),
        },
    );
    match &sacrifice_payable.players[0].pending.active {
        Some(ActivePending::Choice(PendingChoice {
            resolution: ChoiceResolution::MagicTalentSpellSelect { spell_entries },
            ..
        })) => {
            assert_eq!(spell_entries.len(), 2);
            assert_eq!(spell_entries[1].mode, EffectMode::Powered);
        }
        other => panic!("Expected Basic + Powered Offering choices, got {other:?}"),
    }
    apply_action(&mut sacrifice_payable, &mut undo, LegalAction::ResolveChoice { choice_index: 1 });
    assert!(!sacrifice_payable.players[0].pending.has_active());
    assert_eq!(sacrifice_payable.players[0].crystals.red, 0);
    assert_eq!(sacrifice_payable.players[0].crystals.green, 0);
    assert_eq!(sacrifice_payable.players[0].combat_accumulator.attack.siege, 4);
}

#[test]
fn magic_talent_powered_card_boost_excludes_booster_payment_from_gain() {
    // 1. Sole Gold token during Day with [Concentration, Magic Talent] and Green Underground Travel:
    //    Concentration spending Gold leaves 0 mana for Magic Talent's gain -> Concentration powered NOT offered.
    let mut sole_gold = setup_state(&[CONCENTRATION, MAGIC_TALENT], &[UNDERGROUND_TRAVEL]);
    give_token(&mut sole_gold, ManaColor::Gold);
    let undo = UndoStack::new();
    let legal = enumerate_legal_actions_with_undo(&sole_gold, 0, &undo);
    assert!(
        !legal.actions.iter().any(|a| matches!(
            a,
            LegalAction::PlayCardPowered { card_id, .. } if card_id.as_str() == CONCENTRATION
        )),
        "Concentration powered must not be offered when its own payment exhausts Magic Talent's gain mana"
    );

    // 2. Green crystal + Gold token during Day with Red Fireball (no Blue mana):
    //    Gold token payment is omitted; Green crystal is auto-spent for Concentration so Gold pays Red Fireball.
    let mut crystal_plus_gold = setup_state(&[CONCENTRATION, MAGIC_TALENT], &[FIREBALL]);
    crystal_plus_gold.players[0].crystals.green = 1;
    give_token(&mut crystal_plus_gold, ManaColor::Gold);
    let mut undo = UndoStack::new();
    apply_action(
        &mut crystal_plus_gold,
        &mut undo,
        LegalAction::PlayCardPowered {
            hand_index: 0,
            card_id: CardId::from(CONCENTRATION),
            mana_color: Some(BasicManaColor::Green),
        },
    );
    assert!(!crystal_plus_gold.players[0].pending.has_active());
    assert_eq!(crystal_plus_gold.players[0].crystals.green, 0);
    assert!(crystal_plus_gold.players[0].pure_mana.is_empty());
    assert_eq!(crystal_plus_gold.players[0].discard, vec![CardId::from(FIREBALL)]);

    // 3. [Concentration, Magic Talent, March] with sole Gold token and Green Underground Travel:
    //    Concentration powered IS offered (March is playable); after spending Gold, Magic Talent is
    //    excluded as an unpayable boost target and March is auto-boosted for +6 Move.
    let mut with_march = setup_state(&[CONCENTRATION, MAGIC_TALENT, MARCH], &[UNDERGROUND_TRAVEL]);
    give_token(&mut with_march, ManaColor::Gold);
    let mut undo = UndoStack::new();
    apply_action(
        &mut with_march,
        &mut undo,
        LegalAction::PlayCardPowered {
            hand_index: 0,
            card_id: CardId::from(CONCENTRATION),
            mana_color: Some(BasicManaColor::Green),
        },
    );
    assert!(!with_march.players[0].pending.has_active());
    assert!(with_march.players[0].pure_mana.is_empty());
    assert_eq!(with_march.players[0].move_points, 6);
    assert_eq!(with_march.players[0].hand, vec![CardId::from(MAGIC_TALENT)]);
}

#[test]
fn card_boost_training_consistent_across_hand_removal() {
    // 1. With only [Concentration, Training] and 2 Green sources (token + crystal),
    //    Training has no remaining action card after both leave hand, so Concentration
    //    powered must be rejected upfront (no unresolvable ManaSourceSelect).
    let mut impossible = setup_state(&[CONCENTRATION, TRAINING], &[]);
    give_token(&mut impossible, ManaColor::Green);
    impossible.players[0].crystals.green = 1;
    let undo = UndoStack::new();
    let legal = enumerate_legal_actions_with_undo(&impossible, 0, &undo);
    assert!(!legal.actions.iter().any(|a| matches!(
        a,
        LegalAction::PlayCardPowered { card_id, .. } if card_id.as_str() == CONCENTRATION
    )));
    assert!(mk_engine::card_play::play_card(&mut impossible, 0, 0, true, Some(BasicManaColor::Green)).is_err());
    assert_eq!(
        impossible.players[0].hand,
        vec![CardId::from(CONCENTRATION), CardId::from(TRAINING)]
    );
    assert!(!impossible.players[0].pending.has_active());

    // 2. With [Concentration, Training, March] and 2 Green sources, Concentration powered
    //    prompts ManaSourceSelect and BOTH payment choices succeed after Concentration leaves hand.
    for payment_choice_index in [0, 1] {
        let mut playable = setup_state(&[CONCENTRATION, TRAINING, MARCH], &[]);
        give_token(&mut playable, ManaColor::Green);
        playable.players[0].crystals.green = 1;
        let mut undo = UndoStack::new();
        apply_action(
            &mut playable,
            &mut undo,
            LegalAction::PlayCardPowered {
                hand_index: 0,
                card_id: CardId::from(CONCENTRATION),
                mana_color: Some(BasicManaColor::Green),
            },
        );
        assert!(matches!(
            playable.players[0].pending.active,
            Some(ActivePending::Choice(PendingChoice {
                resolution: ChoiceResolution::ManaSourceSelect { ref payments, .. },
                ..
            })) if payments.len() == 2
        ));
        apply_action(
            &mut playable,
            &mut undo,
            LegalAction::ResolveChoice {
                choice_index: payment_choice_index,
            },
        );
        // Payment revalidation succeeded and BoostTarget includes Training (index 0) and March (index 1).
        match &playable.players[0].pending.active {
            Some(ActivePending::Choice(PendingChoice {
                resolution: ChoiceResolution::BoostTarget { eligible_hand_indices },
                ..
            })) => {
                assert_eq!(eligible_hand_indices, &vec![0, 1]);
            }
            other => panic!("Expected BoostTarget after ManaSourceSelect, got {other:?}"),
        }
    }
}
