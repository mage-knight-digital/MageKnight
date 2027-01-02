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
        BasicManaColor, CombatPhase, Hero, ManaColor, PvpCombatPhase, PvpSubPhase, RoundPhase,
        TimeOfDay, UnitState,
    },
    events::GameEvent,
    hex::HexCoord,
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
        PvpCombatState, SourceDie, StoredManaDie,
    },
};
use mk_data::cards::{
    CARD_CONCENTRATION, CARD_CURE, CARD_DETERMINATION, CARD_ENERGY_FLOW, CARD_EXPOSE,
    CARD_FIREBALL, CARD_FLAME_WALL, CARD_MAGIC_TALENT, CARD_MANA_BOLT, CARD_MANA_CLAIM, CARD_MARCH,
    CARD_MAXIMAL_EFFECT, CARD_MEDITATION, CARD_MIND_READ, CARD_MIST_FORM, CARD_OFFERING,
    CARD_PROMISE, CARD_RAGE, CARD_RESTORATION, CARD_RUBY_RING, CARD_SNOWSTORM, CARD_SPACE_BENDING,
    CARD_STAMINA, CARD_THREATEN, CARD_TOME_OF_ALL_SPELLS, CARD_TRAINING, CARD_UNDERGROUND_TRAVEL,
    CARD_WHIRLWIND, CARD_WINGS_OF_WIND, CARD_WOUND,
};
use mk_data::enemies::ENEMY_PROWLERS;
use mk_data::skills::{SKILL_KRANG_MANA_ENHANCEMENT, SKILL_TOVAK_MANA_OVERLOAD};
use mk_data::units::UNIT_PEASANTS;

const UNIT_INST_0: &str = "unit_inst_0";
const DIE_0: &str = "die_0";
const DIE_1: &str = "die_1";
const ENEMY_INST_0: &str = "enemy_0";
const MOD_RULE: &str = "test_rule_override";

fn setup_state(hand: &[&str], spells: &[&str]) -> GameState {
    let mut state = create_solo_game(42, Hero::Arythea);
    state.round_phase = RoundPhase::PlayerTurns;
    state.source.dice.clear();
    state.players[0].hand = hand.iter().map(|id| CardId::from(*id)).collect();
    state.offers.spells = spells.iter().map(|id| CardId::from(*id)).collect();
    state.decks.spell_deck = vec![CardId::from(CARD_RESTORATION)];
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

fn push_rule_override(state: &mut GameState, rule: RuleOverride) {
    let player_id = state.players[0].id.clone();
    state.active_modifiers.push(ActiveModifier {
        id: ModifierId::from(MOD_RULE),
        source: ModifierSource::Card {
            card_id: CardId::from(CARD_MAGIC_TALENT),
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
            card_id: CardId::from(CARD_MAGIC_TALENT),
        })
}

fn has_play_powered(state: &GameState, hand_index: usize) -> bool {
    let undo = UndoStack::new();
    enumerate_legal_actions_with_undo(state, 0, &undo)
        .actions
        .contains(&LegalAction::PlayCardPowered {
            hand_index,
            card_id: CardId::from(CARD_MAGIC_TALENT),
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
    let state = setup_state(&[CARD_MAGIC_TALENT, CARD_MARCH], &[CARD_MIND_READ]);
    assert!(
        !has_play_basic(&state, 0),
        "Magic Talent basic must not be playable with unmatched hand card (Green March vs White Mind Read) and zero mana"
    );
}

#[test]
fn magic_talent_basic_rejects_artifacts_and_wounds_as_discards() {
    let mut state = setup_state(&[CARD_MAGIC_TALENT, CARD_RUBY_RING, CARD_WOUND], &[CARD_MIND_READ, CARD_UNDERGROUND_TRAVEL]);
    give_token(&mut state, ManaColor::White);
    give_token(&mut state, ManaColor::Green);
    assert!(
        !has_play_basic(&state, 0),
        "Artifacts and wounds have no color and cannot be discarded for Magic Talent basic (S3/O4)"
    );
}

#[test]
fn magic_talent_basic_requires_matching_color_spell() {
    let mut state = setup_state(&[CARD_MAGIC_TALENT, CARD_MARCH], &[CARD_MIND_READ]);
    give_token(&mut state, ManaColor::White);
    give_token(&mut state, ManaColor::Green);
    assert!(
        !has_play_basic(&state, 0),
        "Green March does not match White Mind Read"
    );

    state.offers.spells.push(CardId::from(CARD_UNDERGROUND_TRAVEL));
    assert!(has_play_basic(&state, 0));

    let mut undo = UndoStack::new();
    apply_action(
        &mut state,
        &mut undo,
        LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_MAGIC_TALENT),
        },
    );
    assert!(state.players[0].hand.is_empty());
    assert_eq!(state.players[0].discard, vec![CardId::from(CARD_MARCH)]);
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
        .any(|id| id.as_str() == CARD_UNDERGROUND_TRAVEL));
}

#[test]
fn magic_talent_basic_allows_spell_in_hand_as_discard() {
    let mut state = setup_state(&[CARD_MAGIC_TALENT, CARD_EXPOSE], &[CARD_MIND_READ]);
    state.players[0].crystals.white = 1;
    assert!(has_play_basic(&state, 0));

    let mut undo = UndoStack::new();
    apply_action(
        &mut state,
        &mut undo,
        LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_MAGIC_TALENT),
        },
    );
    // Auto-discarded White spell Expose, auto-paid White crystal, paused on MindReadColorSelect.
    assert_eq!(state.players[0].discard, vec![CardId::from(CARD_EXPOSE)]);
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
    assert!(state.offers.spells.iter().any(|id| id.as_str() == CARD_MIND_READ));
}

#[test]
fn magic_talent_basic_allows_second_copy_of_magic_talent_as_discard() {
    let mut state = setup_state(&[CARD_MAGIC_TALENT, CARD_MAGIC_TALENT], &[CARD_MIST_FORM]);
    give_token(&mut state, ManaColor::Blue);
    assert!(has_play_basic(&state, 0));

    let mut undo = UndoStack::new();
    apply_action(
        &mut state,
        &mut undo,
        LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_MAGIC_TALENT),
        },
    );
    assert!(state.players[0].hand.is_empty());
    assert_eq!(state.players[0].discard, vec![CardId::from(CARD_MAGIC_TALENT)]);
    assert!(state.players[0].pure_mana.is_empty());
    assert_eq!(state.players[0].move_points, 4);
    assert!(state.offers.spells.iter().any(|id| id.as_str() == CARD_MIST_FORM));
}

#[test]
fn magic_talent_basic_requires_legal_spell_mana_payment() {
    // No mana
    let state = setup_state(&[CARD_MAGIC_TALENT, CARD_PROMISE], &[CARD_MIND_READ]);
    assert!(!has_play_basic(&state, 0));

    // Wrong color mana
    let mut wrong_color = setup_state(&[CARD_MAGIC_TALENT, CARD_PROMISE], &[CARD_MIND_READ]);
    give_token(&mut wrong_color, ManaColor::Red);
    assert!(!has_play_basic(&wrong_color, 0));

    // Gold token at Night (forbidden for spells without AllowGoldAtNight)
    let mut night_gold = setup_state(&[CARD_MAGIC_TALENT, CARD_PROMISE], &[CARD_MIND_READ]);
    night_gold.time_of_day = TimeOfDay::Night;
    give_token(&mut night_gold, ManaColor::Gold);
    assert!(!has_play_basic(&night_gold, 0));

    // Gold token in Day Dungeon (night mana rules forbid gold)
    let mut dungeon_gold = setup_state(&[CARD_MAGIC_TALENT, CARD_PROMISE], &[CARD_MIND_READ]);
    enter_test_combat(&mut dungeon_gold, CombatPhase::RangedSiege, true);
    give_token(&mut dungeon_gold, ManaColor::Gold);
    assert!(!has_play_basic(&dungeon_gold, 0));

    // Depleted White die
    let mut depleted = setup_state(&[CARD_MAGIC_TALENT, CARD_PROMISE], &[CARD_MIND_READ]);
    add_die(&mut depleted, DIE_0, ManaColor::White, true);
    assert!(!has_play_basic(&depleted, 0));

    // Usable White Source die
    let mut with_die = setup_state(&[CARD_MAGIC_TALENT, CARD_PROMISE], &[CARD_MIND_READ]);
    add_die(&mut with_die, DIE_0, ManaColor::White, false);
    assert!(has_play_basic(&with_die, 0));
    let mut undo = UndoStack::new();
    apply_action(
        &mut with_die,
        &mut undo,
        LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_MAGIC_TALENT),
        },
    );
    assert!(with_die.players[0]
        .flags
        .contains(PlayerFlags::USED_MANA_FROM_SOURCE));
    assert_eq!(with_die.players[0].discard, vec![CardId::from(CARD_PROMISE)]);

    // Gold Source die during Day
    let mut day_gold_die = setup_state(&[CARD_MAGIC_TALENT, CARD_PROMISE], &[CARD_MIND_READ]);
    add_die(&mut day_gold_die, DIE_0, ManaColor::Gold, false);
    assert!(has_play_basic(&day_gold_die, 0));
    let mut undo = UndoStack::new();
    apply_action(
        &mut day_gold_die,
        &mut undo,
        LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_MAGIC_TALENT),
        },
    );
    assert!(day_gold_die.players[0]
        .flags
        .contains(PlayerFlags::USED_MANA_FROM_SOURCE));
}

#[test]
fn magic_talent_basic_multiple_payment_sources_presents_mana_source_select() {
    let mut state = setup_state(&[CARD_MAGIC_TALENT, CARD_PROMISE], &[CARD_MIND_READ]);
    give_token(&mut state, ManaColor::White);
    state.players[0].crystals.white = 1;

    let mut undo = UndoStack::new();
    apply_action(
        &mut state,
        &mut undo,
        LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_MAGIC_TALENT),
        },
    );

    assert_eq!(state.players[0].discard, vec![CardId::from(CARD_PROMISE)]);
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
    assert!(state.offers.spells.iter().any(|id| id.as_str() == CARD_MIND_READ));
}

#[test]
fn magic_talent_basic_multiple_discards_prompts_privately_and_filters_by_color() {
    let mut state = create_two_player_game(42, Hero::Arythea, Hero::Tovak);
    state.round_phase = RoundPhase::PlayerTurns;
    state.source.dice.clear();
    state.players[0].hand = [CARD_MAGIC_TALENT, CARD_PROMISE, CARD_MARCH, CARD_RAGE]
        .into_iter()
        .map(CardId::from)
        .collect();
    state.offers.spells = [CARD_MIND_READ, CARD_WINGS_OF_WIND, CARD_UNDERGROUND_TRAVEL]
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
            card_id: CardId::from(CARD_MAGIC_TALENT),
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

    assert_eq!(state.players[0].discard, vec![CardId::from(CARD_PROMISE)]);
    let Some(ActivePending::Choice(spell_choice)) = &state.players[0].pending.active else {
        panic!("expected MagicTalentSpellSelect");
    };
    let ChoiceResolution::MagicTalentSpellSelect { spell_entries } = &spell_choice.resolution
    else {
        panic!("expected MagicTalentSpellSelect, got {:?}", spell_choice.resolution);
    };
    assert_eq!(spell_entries.len(), 2);
    assert_eq!(spell_entries[0].spell_id.as_str(), CARD_MIND_READ);
    assert_eq!(spell_entries[1].spell_id.as_str(), CARD_WINGS_OF_WIND);
}

#[test]
fn magic_talent_basic_blocks_combat_spells_outside_combat() {
    let mut state = setup_state(&[CARD_MAGIC_TALENT, CARD_RAGE], &[CARD_FIREBALL]);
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
            card_id: CardId::from(CARD_MAGIC_TALENT),
        },
    );
    assert_eq!(state.players[0].discard, vec![CardId::from(CARD_RAGE)]);
    assert!(state.players[0].pure_mana.is_empty());
    assert_eq!(state.players[0].combat_accumulator.attack.ranged, 5);
    assert!(state.offers.spells.iter().any(|id| id.as_str() == CARD_FIREBALL));
}

#[test]
fn magic_talent_basic_blocks_healing_spells_during_combat() {
    // 1. Restoration (Green Healing) blocked in every combat phase, including AssignDamage,
    //    even with a wound in hand to heal.
    for phase in [
        CombatPhase::RangedSiege,
        CombatPhase::Block,
        CombatPhase::Attack,
        CombatPhase::AssignDamage,
    ] {
        let mut state = setup_state(
            &[CARD_MAGIC_TALENT, CARD_MARCH, CARD_WOUND],
            &[CARD_RESTORATION],
        );
        give_token(&mut state, ManaColor::Green);
        enter_test_combat(&mut state, phase, false);
        assert!(
            !has_play_basic(&state, 0),
            "Restoration (Healing) must not be castable in combat phase {phase:?} (S5)"
        );
    }

    // Outside combat, Restoration IS castable when there is a wound to heal.
    let mut outside = setup_state(
        &[CARD_MAGIC_TALENT, CARD_MARCH, CARD_WOUND],
        &[CARD_RESTORATION],
    );
    give_token(&mut outside, ManaColor::Green);
    assert!(has_play_basic(&outside, 0));

    // 2. Energy Flow (Green Healing) with spent unit: allowed outside combat, blocked in combat.
    let mut ef = setup_state(&[CARD_MAGIC_TALENT, CARD_MARCH], &[CARD_ENERGY_FLOW]);
    give_token(&mut ef, ManaColor::Green);
    ef.players[0].units.push(PlayerUnit {
        instance_id: UnitInstanceId::from(UNIT_INST_0),
        unit_id: UnitId::from(UNIT_PEASANTS),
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

    // 3. Cure basic (Green Healing) with wound in hand: allowed outside combat, blocked in combat.
    let mut cure = setup_state(&[CARD_MAGIC_TALENT, CARD_MARCH, CARD_WOUND], &[CARD_CURE]);
    give_token(&mut cure, ManaColor::Green);
    assert!(has_play_basic(&cure, 0));
    enter_test_combat(&mut cure, CombatPhase::Block, false);
    assert!(!has_play_basic(&cure, 0));
}

#[test]
fn magic_talent_basic_casts_powered_spell_at_night_and_blocks_in_day() {
    // During Day with Red + Black tokens: only Fireball basic is offered (auto-casts Basic).
    let mut day = setup_state(&[CARD_MAGIC_TALENT, CARD_RAGE], &[CARD_FIREBALL]);
    enter_test_combat(&mut day, CombatPhase::RangedSiege, false);
    give_token(&mut day, ManaColor::Red);
    give_token(&mut day, ManaColor::Black);
    let mut undo = UndoStack::new();
    apply_action(
        &mut day,
        &mut undo,
        LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_MAGIC_TALENT),
        },
    );
    assert!(!day.players[0].pending.has_active());
    assert_eq!(day.players[0].combat_accumulator.attack.ranged, 5);
    assert_eq!(day.players[0].combat_accumulator.attack.siege, 0);

    // During Night with Red + Black tokens: both Fireball Basic and Powered are offered.
    let mut night = setup_state(&[CARD_MAGIC_TALENT, CARD_RAGE], &[CARD_FIREBALL]);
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
            card_id: CardId::from(CARD_MAGIC_TALENT),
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
    assert!(night.players[0].hand.iter().any(|c| c.as_str() == CARD_WOUND));
    assert!(night.offers.spells.iter().any(|s| s.as_str() == CARD_FIREBALL));
}

#[test]
fn magic_talent_basic_cure_powered_disease_playable_in_combat_at_night() {
    let mut state = setup_state(&[CARD_MAGIC_TALENT, CARD_MARCH, CARD_WOUND], &[CARD_CURE]);
    state.time_of_day = TimeOfDay::Night;
    enter_test_combat(&mut state, CombatPhase::Block, false);
    give_token(&mut state, ManaColor::Green);
    give_token(&mut state, ManaColor::Black);

    // Cure basic is Healing (blocked in combat), but Cure powered (Disease) is Combat (allowed at night).
    assert!(has_play_basic(&state, 0));
    let mut undo = UndoStack::new();
    apply_action(
        &mut state,
        &mut undo,
        LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_MAGIC_TALENT),
        },
    );
    // Auto-selects Disease (the only castable mode), spending Green + Black and leaving Cure in offer.
    assert!(state.players[0].pure_mana.is_empty());
    assert!(state.players[0].discard.iter().any(|c| c.as_str() == CARD_MARCH));
    assert!(state.offers.spells.iter().any(|s| s.as_str() == CARD_CURE));
}

#[test]
fn magic_talent_basic_respects_cannot_power_spells_for_powered_cast() {
    let mut state = setup_state(&[CARD_MAGIC_TALENT, CARD_RAGE], &[CARD_FIREBALL]);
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
            card_id: CardId::from(CARD_MAGIC_TALENT),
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
    let mut state = setup_state(&[CARD_PROMISE, CARD_MARCH], &[CARD_MIND_READ, CARD_WINGS_OF_WIND, CARD_UNDERGROUND_TRAVEL]);
    give_token(&mut state, ManaColor::White);
    state.players[0].crystals.white = 1; // 2 White payment sources -> ManaSourceSelect
    give_token(&mut state, ManaColor::Green);

    let mut queue = EffectQueue::new();
    queue.push(CardEffect::MagicTalentBasic, Some(CardId::from(CARD_MAGIC_TALENT)));
    queue.push(CardEffect::GainMove { amount: 3 }, Some(CardId::from(CARD_MARCH)));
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
        card_id: Some(CardId::from(CARD_MAGIC_TALENT)),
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
    let mut with_crystal = setup_state(&[CARD_MAGIC_TALENT], &[CARD_FIREBALL]);
    give_token(&mut with_crystal, ManaColor::Blue);
    with_crystal.players[0].crystals.red = 1;
    assert!(has_play_powered(&with_crystal, 0));
    let mut undo = UndoStack::new();
    apply_action(
        &mut with_crystal,
        &mut undo,
        LegalAction::PlayCardPowered {
            hand_index: 0,
            card_id: CardId::from(CARD_MAGIC_TALENT),
            mana_color: Some(BasicManaColor::Blue),
        },
    );
    assert_eq!(with_crystal.players[0].crystals.red, 0);
    assert_eq!(with_crystal.players[0].spent_crystals_this_turn.red, 1);
    assert_eq!(with_crystal.players[0].discard, vec![CardId::from(CARD_FIREBALL)]);
    assert!(!with_crystal.offers.spells.iter().any(|id| id.as_str() == CARD_FIREBALL));

    // 2. Usable shared Source die (S12)
    let mut with_die = setup_state(&[CARD_MAGIC_TALENT], &[CARD_FIREBALL]);
    give_token(&mut with_die, ManaColor::Blue);
    add_die(&mut with_die, DIE_0, ManaColor::Red, false);
    assert!(has_play_powered(&with_die, 0));
    let mut undo = UndoStack::new();
    apply_action(
        &mut with_die,
        &mut undo,
        LegalAction::PlayCardPowered {
            hand_index: 0,
            card_id: CardId::from(CARD_MAGIC_TALENT),
            mana_color: Some(BasicManaColor::Blue),
        },
    );
    assert!(with_die.players[0]
        .flags
        .contains(PlayerFlags::USED_MANA_FROM_SOURCE));
    assert_eq!(with_die.players[0].discard, vec![CardId::from(CARD_FIREBALL)]);

    // 3. Mana Steal reserved die (even when shared Source die was already used)
    let mut with_mana_steal = setup_state(&[CARD_MAGIC_TALENT], &[CARD_FIREBALL]);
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
            card_id: CardId::from(CARD_MAGIC_TALENT),
            mana_color: Some(BasicManaColor::Blue),
        },
    );
    assert!(with_mana_steal.players[0].tactic_state.mana_steal_used_this_turn);
    assert_eq!(with_mana_steal.players[0].discard, vec![CardId::from(CARD_FIREBALL)]);

    // 4. Gold token during Day (S4)
    let mut with_gold_token = setup_state(&[CARD_MAGIC_TALENT], &[CARD_FIREBALL]);
    give_token(&mut with_gold_token, ManaColor::Blue);
    give_token(&mut with_gold_token, ManaColor::Gold);
    assert!(has_play_powered(&with_gold_token, 0));
    let mut undo = UndoStack::new();
    apply_action(
        &mut with_gold_token,
        &mut undo,
        LegalAction::PlayCardPowered {
            hand_index: 0,
            card_id: CardId::from(CARD_MAGIC_TALENT),
            mana_color: Some(BasicManaColor::Blue),
        },
    );
    // Blue token automatically chosen to power Magic Talent so Gold token pays for Red Fireball.
    assert!(with_gold_token.players[0].pure_mana.is_empty());
    assert_eq!(with_gold_token.players[0].discard, vec![CardId::from(CARD_FIREBALL)]);

    // 5. Gold Source die during Day (S4 + S12)
    let mut with_gold_die = setup_state(&[CARD_MAGIC_TALENT], &[CARD_FIREBALL]);
    give_token(&mut with_gold_die, ManaColor::Blue);
    add_die(&mut with_gold_die, DIE_0, ManaColor::Gold, false);
    assert!(has_play_powered(&with_gold_die, 0));
    let mut undo = UndoStack::new();
    apply_action(
        &mut with_gold_die,
        &mut undo,
        LegalAction::PlayCardPowered {
            hand_index: 0,
            card_id: CardId::from(CARD_MAGIC_TALENT),
            mana_color: Some(BasicManaColor::Blue),
        },
    );
    assert!(with_gold_die.players[0]
        .flags
        .contains(PlayerFlags::USED_MANA_FROM_SOURCE));
    assert_eq!(with_gold_die.players[0].discard, vec![CardId::from(CARD_FIREBALL)]);
}

#[test]
fn magic_talent_powered_rejects_gold_at_night_and_dungeon_unless_overridden() {
    let mut night = setup_state(&[CARD_MAGIC_TALENT], &[CARD_FIREBALL]);
    night.time_of_day = TimeOfDay::Night;
    give_token(&mut night, ManaColor::Blue);
    give_token(&mut night, ManaColor::Gold);
    assert!(!has_play_powered(&night, 0));

    let mut dungeon = setup_state(&[CARD_MAGIC_TALENT], &[CARD_FIREBALL]);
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
    let mut single_blue = setup_state(&[CARD_MAGIC_TALENT], &[CARD_SNOWSTORM]);
    single_blue.players[0].crystals.blue = 1;
    assert!(!has_play_powered(&single_blue, 0));

    // Two shared Source dice with only 1 shared die allowance cannot pay both costs.
    let mut one_die_budget = setup_state(&[CARD_MAGIC_TALENT], &[CARD_FIREBALL]);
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
            card_id: CardId::from(CARD_MAGIC_TALENT),
            mana_color: Some(BasicManaColor::Blue),
        },
    );
    assert_eq!(one_die_budget.players[0].used_die_ids.len(), 2);
    assert_eq!(one_die_budget.players[0].discard, vec![CardId::from(CARD_FIREBALL)]);

    // Blue crystal + Gold token at Day with Red Fireball: must auto-spend Blue crystal to power
    // Magic Talent so Gold token pays for Red Fireball (not waste Gold on Blue and stall).
    let mut crystal_plus_gold = setup_state(&[CARD_MAGIC_TALENT], &[CARD_FIREBALL]);
    crystal_plus_gold.players[0].crystals.blue = 1;
    give_token(&mut crystal_plus_gold, ManaColor::Gold);
    assert!(has_play_powered(&crystal_plus_gold, 0));
    let mut undo = UndoStack::new();
    apply_action(
        &mut crystal_plus_gold,
        &mut undo,
        LegalAction::PlayCardPowered {
            hand_index: 0,
            card_id: CardId::from(CARD_MAGIC_TALENT),
            mana_color: Some(BasicManaColor::Blue),
        },
    );
    assert_eq!(crystal_plus_gold.players[0].crystals.blue, 0);
    assert!(crystal_plus_gold.players[0].pure_mana.is_empty());
    assert_eq!(crystal_plus_gold.players[0].discard, vec![CardId::from(CARD_FIREBALL)]);
}

#[test]
fn magic_talent_powered_card_boost_needs_only_second_mana() {
    let mut state = setup_state(&[CARD_CONCENTRATION, CARD_MAGIC_TALENT], &[CARD_FIREBALL]);
    give_token(&mut state, ManaColor::Green); // Pays Concentration powered (CardBoost)
    state.players[0].crystals.red = 1; // No Blue mana at all; CardBoost powers Magic Talent for free.
    let mut undo = UndoStack::new();
    apply_action(
        &mut state,
        &mut undo,
        LegalAction::PlayCardPowered {
            hand_index: 0,
            card_id: CardId::from(CARD_CONCENTRATION),
            mana_color: Some(BasicManaColor::Green),
        },
    );
    assert!(state.players[0].pure_mana.is_empty());
    assert_eq!(state.players[0].crystals.red, 0);
    assert_eq!(state.players[0].discard, vec![CardId::from(CARD_FIREBALL)]);
}

#[test]
fn magic_talent_powered_mana_enhancement_claims_first_spent_color_consistently() {
    // 1. Blue powering token + Red gain token: Blue was spent first, so Mana Enhancement
    //    must mark Blue on BOTH the single-spell auto path and the multi-spell choice path.
    for (spells, needs_choice) in [(&[CARD_FIREBALL][..], false), (&[CARD_FIREBALL, CARD_FLAME_WALL][..], true)] {
        let mut state = setup_state(&[CARD_MAGIC_TALENT], spells);
        state.players[0].hero = Hero::Krang;
        state.players[0].skills = vec![SkillId::from(SKILL_KRANG_MANA_ENHANCEMENT)];
        give_token(&mut state, ManaColor::Blue);
        give_token(&mut state, ManaColor::Red);

        let mut undo = UndoStack::new();
        apply_action(
            &mut state,
            &mut undo,
            LegalAction::PlayCardPowered {
                hand_index: 0,
                card_id: CardId::from(CARD_MAGIC_TALENT),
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
        assert_eq!(state.players[0].discard, vec![CardId::from(CARD_FIREBALL)]);
    }

    // 2. Gold powering token + Red gain token: Gold does not trigger Mana Enhancement,
    //    so Red triggers it consistently on BOTH single-spell and multi-spell paths.
    for (spells, needs_choice) in [(&[CARD_FIREBALL][..], false), (&[CARD_FIREBALL, CARD_FLAME_WALL][..], true)] {
        let mut state = setup_state(&[CARD_MAGIC_TALENT], spells);
        state.players[0].hero = Hero::Krang;
        state.players[0].skills = vec![SkillId::from(SKILL_KRANG_MANA_ENHANCEMENT)];
        give_token(&mut state, ManaColor::Gold);
        give_token(&mut state, ManaColor::Red);

        let mut undo = UndoStack::new();
        apply_action(
            &mut state,
            &mut undo,
            LegalAction::PlayCardPowered {
                hand_index: 0,
                card_id: CardId::from(CARD_MAGIC_TALENT),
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
        assert_eq!(state.players[0].discard, vec![CardId::from(CARD_FIREBALL)]);
    }
}

#[test]
fn magic_talent_stale_pending_choices_fail_without_mutating_state() {
    // 1. Stale MagicTalentDiscardSelect (hand card replaced by colorless wound) leaves full state unchanged.
    let mut discard_state = setup_state(&[CARD_WOUND], &[CARD_MIND_READ]);
    give_token(&mut discard_state, ManaColor::White);
    discard_state.players[0].pending.active = Some(ActivePending::Choice(PendingChoice {
        card_id: Some(CardId::from(CARD_MAGIC_TALENT)),
        skill_id: None,
        unit_instance_id: None,
        options: vec![CardEffect::Noop],
        continuation: vec![ContinuationEntry {
            effect: CardEffect::GainMove { amount: 2 },
            source_card_id: Some(CardId::from(CARD_MARCH)),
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
    let mut spell_state = setup_state(&[], &[CARD_MIND_READ]);
    spell_state.players[0].pending.active = Some(ActivePending::Choice(PendingChoice {
        card_id: Some(CardId::from(CARD_MAGIC_TALENT)),
        skill_id: None,
        unit_instance_id: None,
        options: vec![CardEffect::Noop],
        continuation: vec![ContinuationEntry {
            effect: CardEffect::GainMove { amount: 2 },
            source_card_id: Some(CardId::from(CARD_MARCH)),
        }],
        movement_bonus_applied: false,
        resolution: ChoiceResolution::MagicTalentSpellSelect {
            spell_entries: vec![MagicTalentSpellEntry {
                offer_index: 0,
                spell_id: CardId::from(CARD_MIND_READ),
                spell_color: BasicManaColor::White,
                mode: EffectMode::Basic,
            }],
        },
    }));
    let spell_before = serde_json::to_value(&spell_state).unwrap();
    assert!(resolve_pending_choice(&mut spell_state, 0, 0).is_err());
    assert_eq!(serde_json::to_value(&spell_state).unwrap(), spell_before);

    // 3. Stale MagicTalentGainSelect with no mana leaves complete state (pending, offer, discard, continuation) unchanged.
    let mut gain_state = setup_state(&[], &[CARD_FIREBALL]);
    gain_state.players[0].pending.active = Some(ActivePending::Choice(PendingChoice {
        card_id: Some(CardId::from(CARD_MAGIC_TALENT)),
        skill_id: None,
        unit_instance_id: None,
        options: vec![CardEffect::Noop],
        continuation: vec![ContinuationEntry {
            effect: CardEffect::GainMove { amount: 2 },
            source_card_id: Some(CardId::from(CARD_MARCH)),
        }],
        movement_bonus_applied: false,
        resolution: ChoiceResolution::MagicTalentGainSelect {
            gain_entries: vec![(0, CardId::from(CARD_FIREBALL), BasicManaColor::Red)],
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
        let mut state = setup_state(&[CARD_MAGIC_TALENT, CARD_PROMISE], &[CARD_WHIRLWIND]);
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
                card_id: CardId::from(CARD_MAGIC_TALENT),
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
    let mut attack_state = setup_state(&[CARD_MAGIC_TALENT, CARD_PROMISE], &[CARD_WHIRLWIND]);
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
            card_id: CardId::from(CARD_MAGIC_TALENT),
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
    let mut one_blue = setup_state(&[CARD_MAGIC_TALENT, CARD_DETERMINATION], &[CARD_MANA_BOLT]);
    enter_test_combat(&mut one_blue, CombatPhase::RangedSiege, false);
    give_token(&mut one_blue, ManaColor::Blue);
    assert!(!has_play_basic(&one_blue, 0));

    // 2. Mana Bolt with Blue crystal + Blue token: either can cast it, since the other pays
    //    Mana Bolt's second mana (#1319), so the cast asks for its source, then the remaining
    //    Blue mana pays for Ice Attack 8.
    let mut crystal_and_token = setup_state(&[CARD_MAGIC_TALENT, CARD_DETERMINATION], &[CARD_MANA_BOLT]);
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
            card_id: CardId::from(CARD_MAGIC_TALENT),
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
    let mut sole_die = setup_state(&[CARD_MAGIC_TALENT, CARD_DETERMINATION], &[CARD_MANA_CLAIM]);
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
            card_id: CardId::from(CARD_MAGIC_TALENT),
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
    let mut sacrifice_unpayable = setup_state(&[CARD_MAGIC_TALENT, CARD_RAGE], &[CARD_OFFERING]);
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
            card_id: CardId::from(CARD_MAGIC_TALENT),
        },
    );
    // Only Offering basic was castable: spends Red crystal, gains Red crystal back, leaves Black token.
    assert!(!sacrifice_unpayable.players[0].pending.has_active());
    assert_eq!(sacrifice_unpayable.players[0].crystals.red, 1);
    assert_eq!(sacrifice_unpayable.players[0].crystals.green, 1);
    assert_eq!(sacrifice_unpayable.players[0].pure_mana.len(), 1);
    assert_eq!(sacrifice_unpayable.players[0].pure_mana[0].color, ManaColor::Black);

    // Adding a Red token makes powered Sacrifice payable via [Red token, Black token] (omitting Red crystal).
    let mut sacrifice_payable = setup_state(&[CARD_MAGIC_TALENT, CARD_RAGE], &[CARD_OFFERING]);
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
            card_id: CardId::from(CARD_MAGIC_TALENT),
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
    let mut sole_gold = setup_state(&[CARD_CONCENTRATION, CARD_MAGIC_TALENT], &[CARD_UNDERGROUND_TRAVEL]);
    give_token(&mut sole_gold, ManaColor::Gold);
    let undo = UndoStack::new();
    let legal = enumerate_legal_actions_with_undo(&sole_gold, 0, &undo);
    assert!(
        !legal.actions.iter().any(|a| matches!(
            a,
            LegalAction::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_CONCENTRATION
        )),
        "Concentration powered must not be offered when its own payment exhausts Magic Talent's gain mana"
    );

    // 2. Green crystal + Gold token during Day with Red Fireball (no Blue mana):
    //    Gold token payment is omitted; Green crystal is auto-spent for Concentration so Gold pays Red Fireball.
    let mut crystal_plus_gold = setup_state(&[CARD_CONCENTRATION, CARD_MAGIC_TALENT], &[CARD_FIREBALL]);
    crystal_plus_gold.players[0].crystals.green = 1;
    give_token(&mut crystal_plus_gold, ManaColor::Gold);
    let mut undo = UndoStack::new();
    apply_action(
        &mut crystal_plus_gold,
        &mut undo,
        LegalAction::PlayCardPowered {
            hand_index: 0,
            card_id: CardId::from(CARD_CONCENTRATION),
            mana_color: Some(BasicManaColor::Green),
        },
    );
    assert!(!crystal_plus_gold.players[0].pending.has_active());
    assert_eq!(crystal_plus_gold.players[0].crystals.green, 0);
    assert!(crystal_plus_gold.players[0].pure_mana.is_empty());
    assert_eq!(crystal_plus_gold.players[0].discard, vec![CardId::from(CARD_FIREBALL)]);

    // 3. [Concentration, Magic Talent, March] with sole Gold token and Green Underground Travel:
    //    Concentration powered IS offered (March is playable); after spending Gold, Magic Talent is
    //    excluded as an unpayable boost target and March is auto-boosted for +6 Move.
    let mut with_march = setup_state(&[CARD_CONCENTRATION, CARD_MAGIC_TALENT, CARD_MARCH], &[CARD_UNDERGROUND_TRAVEL]);
    give_token(&mut with_march, ManaColor::Gold);
    let mut undo = UndoStack::new();
    apply_action(
        &mut with_march,
        &mut undo,
        LegalAction::PlayCardPowered {
            hand_index: 0,
            card_id: CardId::from(CARD_CONCENTRATION),
            mana_color: Some(BasicManaColor::Green),
        },
    );
    assert!(!with_march.players[0].pending.has_active());
    assert!(with_march.players[0].pure_mana.is_empty());
    assert_eq!(with_march.players[0].move_points, 6);
    assert_eq!(with_march.players[0].hand, vec![CardId::from(CARD_MAGIC_TALENT)]);
}

#[test]
fn card_boost_training_consistent_across_hand_removal() {
    // 1. With only [Concentration, Training] and 2 Green sources (token + crystal),
    //    Training has no remaining action card after both leave hand, so Concentration
    //    powered must be rejected upfront (no unresolvable ManaSourceSelect).
    let mut impossible = setup_state(&[CARD_CONCENTRATION, CARD_TRAINING], &[]);
    give_token(&mut impossible, ManaColor::Green);
    impossible.players[0].crystals.green = 1;
    let undo = UndoStack::new();
    let legal = enumerate_legal_actions_with_undo(&impossible, 0, &undo);
    assert!(!legal.actions.iter().any(|a| matches!(
        a,
        LegalAction::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_CONCENTRATION
    )));
    assert!(mk_engine::card_play::play_card(&mut impossible, 0, 0, true, Some(BasicManaColor::Green)).is_err());
    assert_eq!(
        impossible.players[0].hand,
        vec![CardId::from(CARD_CONCENTRATION), CardId::from(CARD_TRAINING)]
    );
    assert!(!impossible.players[0].pending.has_active());

    // 2. With [Concentration, Training, March] and 2 Green sources, Concentration powered
    //    prompts ManaSourceSelect and BOTH payment choices succeed after Concentration leaves hand.
    for payment_choice_index in [0, 1] {
        let mut playable = setup_state(&[CARD_CONCENTRATION, CARD_TRAINING, CARD_MARCH], &[]);
        give_token(&mut playable, ManaColor::Green);
        playable.players[0].crystals.green = 1;
        let mut undo = UndoStack::new();
        apply_action(
            &mut playable,
            &mut undo,
            LegalAction::PlayCardPowered {
                hand_index: 0,
                card_id: CardId::from(CARD_CONCENTRATION),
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

fn time_bending_modifier_source(state: &GameState) -> Option<&ModifierSource> {
    state.active_modifiers.iter().rev().find_map(|m| {
        matches!(
            m.effect,
            ModifierEffect::RuleOverride {
                rule: RuleOverride::TimeBendingActive
            }
        )
        .then_some(&m.source)
    })
}

fn select_magic_talent_time_bending(state: &mut GameState, undo: &mut UndoStack) {
    apply_action(
        state,
        undo,
        LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_MAGIC_TALENT),
        },
    );
    let powered_idx = match &state.players[0].pending.active {
        Some(ActivePending::Choice(PendingChoice {
            resolution: ChoiceResolution::MagicTalentSpellSelect { spell_entries },
            ..
        })) => spell_entries
            .iter()
            .position(|e| {
                e.spell_id.as_str() == CARD_SPACE_BENDING && e.mode == EffectMode::Powered
            })
            .expect("Powered Space Bending (Time Bending) must be offered"),
        other => panic!("Expected MagicTalentSpellSelect, got {other:?}"),
    };
    apply_action(
        state,
        undo,
        LegalAction::ResolveChoice {
            choice_index: powered_idx,
        },
    );
}

#[test]
fn magic_talent_time_bending_sets_aside_magic_talent_and_returns_at_round_end() {
    let mut state = create_two_player_game(42, Hero::Arythea, Hero::Tovak);
    state.round_phase = RoundPhase::PlayerTurns;
    state.time_of_day = TimeOfDay::Night;
    state.turn_order = vec![state.players[0].id.clone(), state.players[1].id.clone()];
    state.current_player_index = 0;
    state.source.dice.clear();
    state.offers.spells = vec![CardId::from(CARD_SPACE_BENDING)];
    state.decks.spell_deck = vec![CardId::from(CARD_RESTORATION)];
    state.players[0].hand = [CARD_MARCH, CARD_MAGIC_TALENT, CARD_SNOWSTORM]
        .into_iter()
        .map(CardId::from)
        .collect();
    state.players[0].deck.clear();
    state.players[1]
        .flags
        .insert(PlayerFlags::ROUND_ORDER_TOKEN_FLIPPED);
    give_token(&mut state, ManaColor::Blue);
    give_token(&mut state, ManaColor::Black);
    let mut undo = UndoStack::new();

    // Play March first so we verify other played cards return to hand.
    apply_action(
        &mut state,
        &mut undo,
        LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_MARCH),
        },
    );
    // Magic Talent basic auto-discards Snowstorm (only Blue card matching Space Bending).
    select_magic_talent_time_bending(&mut state, &mut undo);
    assert!(!state.players[0].pending.has_active());
    assert_eq!(
        time_bending_modifier_source(&state),
        Some(&ModifierSource::Card {
            card_id: CardId::from(CARD_MAGIC_TALENT),
            player_id: state.players[0].id.clone(),
        })
    );

    apply_action(&mut state, &mut undo, LegalAction::EndTurn);

    let player = &state.players[0];
    assert!(player.flags.contains(PlayerFlags::IS_TIME_BENT_TURN));
    assert_eq!(
        player.time_bending_set_aside_cards,
        vec![CardId::from(CARD_MAGIC_TALENT)]
    );
    assert_eq!(player.hand, vec![CardId::from(CARD_MARCH)]);
    assert!(!player.hand.contains(&CardId::from(CARD_MAGIC_TALENT)));

    // Round end returns the set-aside Magic Talent into the player's deck.
    apply_action(&mut state, &mut undo, LegalAction::AnnounceEndOfRound);
    assert_eq!(state.round, 2);
    let player = &state.players[0];
    assert!(player.time_bending_set_aside_cards.is_empty());
    assert!(
        player.deck.contains(&CardId::from(CARD_MAGIC_TALENT))
            || player.hand.contains(&CardId::from(CARD_MAGIC_TALENT))
    );
}

#[test]
fn magic_talent_time_bending_via_mana_source_select_sets_aside_magic_talent() {
    for payment_choice_index in [0, 1] {
        let mut state = setup_state(
            &[CARD_MARCH, CARD_MAGIC_TALENT, CARD_SNOWSTORM],
            &[CARD_SPACE_BENDING],
        );
        state.time_of_day = TimeOfDay::Night;
        give_token(&mut state, ManaColor::Blue);
        state.players[0].crystals.blue = 1;
        give_token(&mut state, ManaColor::Black);
        let mut undo = UndoStack::new();

        apply_action(
            &mut state,
            &mut undo,
            LegalAction::PlayCardBasic {
                hand_index: 0,
                card_id: CardId::from(CARD_MARCH),
            },
        );
        select_magic_talent_time_bending(&mut state, &mut undo);
        assert!(matches!(
            state.players[0].pending.active,
            Some(ActivePending::Choice(PendingChoice {
                resolution: ChoiceResolution::ManaSourceSelect { ref payments, .. },
                ..
            })) if payments.len() == 2
        ));
        apply_action(
            &mut state,
            &mut undo,
            LegalAction::ResolveChoice {
                choice_index: payment_choice_index,
            },
        );
        assert_eq!(
            time_bending_modifier_source(&state),
            Some(&ModifierSource::Card {
                card_id: CardId::from(CARD_MAGIC_TALENT),
                player_id: state.players[0].id.clone(),
            })
        );

        apply_action(&mut state, &mut undo, LegalAction::EndTurn);

        let player = &state.players[0];
        assert!(player.flags.contains(PlayerFlags::IS_TIME_BENT_TURN));
        assert_eq!(
            player.time_bending_set_aside_cards,
            vec![CardId::from(CARD_MAGIC_TALENT)]
        );
        assert_eq!(player.hand, vec![CardId::from(CARD_MARCH)]);
    }
}

#[test]
fn magic_talent_time_bending_in_pvp_combat_sets_aside_magic_talent() {
    let mut state = create_two_player_game(42, Hero::Arythea, Hero::Tovak);
    state.round_phase = RoundPhase::PlayerTurns;
    state.time_of_day = TimeOfDay::Night;
    state.turn_order = vec![state.players[0].id.clone(), state.players[1].id.clone()];
    state.current_player_index = 0;
    state.source.dice.clear();
    state.offers.spells = vec![CardId::from(CARD_SPACE_BENDING)];
    state.decks.spell_deck = vec![CardId::from(CARD_RESTORATION)];
    state.players[0].hand = [CARD_MARCH, CARD_MAGIC_TALENT, CARD_SNOWSTORM]
        .into_iter()
        .map(CardId::from)
        .collect();
    give_token(&mut state, ManaColor::Blue);
    give_token(&mut state, ManaColor::Black);
    let p0_id = state.players[0].id.clone();
    let p1_id = state.players[1].id.clone();
    let mut undo = UndoStack::new();

    apply_action(
        &mut state,
        &mut undo,
        LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_MARCH),
        },
    );
    state.pvp_combat = Some(Box::new(PvpCombatState {
        aggressor_id: p0_id.clone(),
        aggressor_idx: 0,
        defender_id: p1_id,
        defender_idx: 1,
        combat_hex_coord: HexCoord::new(0, 0),
        aggressor_origin: None,
        is_at_fortified_site: false,
        phase: PvpCombatPhase::Melee,
        sub_phase: PvpSubPhase::Attack,
        current_attacker_id: Some(p0_id.clone()),
        defender_attendance: None,
        consecutive_passes: 0,
        pre_attendance_plunder_checked: false,
        pending_attack: None,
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
    select_magic_talent_time_bending(&mut state, &mut undo);
    assert_eq!(
        time_bending_modifier_source(&state),
        Some(&ModifierSource::Card {
            card_id: CardId::from(CARD_MAGIC_TALENT),
            player_id: p0_id,
        })
    );

    state.pvp_combat = None;
    apply_action(&mut state, &mut undo, LegalAction::EndTurn);

    let player = &state.players[0];
    assert!(player.flags.contains(PlayerFlags::IS_TIME_BENT_TURN));
    assert_eq!(
        player.time_bending_set_aside_cards,
        vec![CardId::from(CARD_MAGIC_TALENT)]
    );
    assert_eq!(player.hand, vec![CardId::from(CARD_MARCH)]);
}

#[test]
fn direct_time_bending_sets_aside_space_bending_control() {
    let mut state = setup_state(&[CARD_MARCH, CARD_SPACE_BENDING], &[]);
    state.time_of_day = TimeOfDay::Night;
    give_token(&mut state, ManaColor::Blue);
    give_token(&mut state, ManaColor::Black);
    let mut undo = UndoStack::new();

    apply_action(
        &mut state,
        &mut undo,
        LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_MARCH),
        },
    );
    apply_action(
        &mut state,
        &mut undo,
        LegalAction::PlayCardPowered {
            hand_index: 0,
            card_id: CardId::from(CARD_SPACE_BENDING),
            mana_color: Some(BasicManaColor::Blue),
        },
    );
    assert_eq!(
        time_bending_modifier_source(&state),
        Some(&ModifierSource::Card {
            card_id: CardId::from(CARD_SPACE_BENDING),
            player_id: state.players[0].id.clone(),
        })
    );

    apply_action(&mut state, &mut undo, LegalAction::EndTurn);

    let player = &state.players[0];
    assert!(player.flags.contains(PlayerFlags::IS_TIME_BENT_TURN));
    assert_eq!(
        player.time_bending_set_aside_cards,
        vec![CardId::from(CARD_SPACE_BENDING)]
    );
    assert_eq!(player.hand, vec![CardId::from(CARD_MARCH)]);
}

#[test]
fn time_bending_sets_aside_at_most_one_matching_copy() {
    let cases = [
        (CARD_MAGIC_TALENT, true, CARD_MAGIC_TALENT),
        (CARD_SPACE_BENDING, true, CARD_SPACE_BENDING),
        (CARD_SPACE_BENDING, false, CARD_SPACE_BENDING),
    ];
    for (duplicate_card, card_source, expected_set_aside) in cases {
        let mut state = setup_state(&[], &[]);
        let player_id = state.players[0].id.clone();
        state.players[0].play_area = vec![
            CardId::from(CARD_MARCH),
            CardId::from(duplicate_card),
            CardId::from(duplicate_card),
        ];
        state.players[0]
            .flags
            .insert(PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN);
        let source = if card_source {
            ModifierSource::Card {
                card_id: CardId::from(expected_set_aside),
                player_id: player_id.clone(),
            }
        } else {
            ModifierSource::Skill {
                skill_id: SkillId::from(SKILL_KRANG_MANA_ENHANCEMENT),
                player_id: player_id.clone(),
            }
        };
        state.active_modifiers.push(ActiveModifier {
            id: ModifierId::from(MOD_RULE),
            source,
            duration: ModifierDuration::Turn,
            scope: ModifierScope::SelfScope,
            effect: ModifierEffect::RuleOverride {
                rule: RuleOverride::TimeBendingActive,
            },
            created_at_round: 1,
            created_by_player_id: player_id,
        });
        let mut undo = UndoStack::new();

        apply_action(&mut state, &mut undo, LegalAction::EndTurn);

        let player = &state.players[0];
        assert!(player.flags.contains(PlayerFlags::IS_TIME_BENT_TURN));
        assert_eq!(
            player.time_bending_set_aside_cards,
            vec![CardId::from(expected_set_aside)]
        );
        assert_eq!(
            player.hand,
            vec![CardId::from(CARD_MARCH), CardId::from(duplicate_card)]
        );
    }
}

#[test]
fn tome_of_all_spells_powered_time_bending_sets_aside_nothing() {
    let mut state = setup_state(
        &[
            CARD_MARCH,
            CARD_SPACE_BENDING,
            CARD_TOME_OF_ALL_SPELLS,
            CARD_DETERMINATION,
        ],
        &[CARD_SPACE_BENDING],
    );
    state.time_of_day = TimeOfDay::Night;
    give_token(&mut state, ManaColor::Blue);
    give_token(&mut state, ManaColor::Black);
    let mut undo = UndoStack::new();

    // Populate play_area with both a generic card and an earlier Space Bending basic cast.
    apply_action(
        &mut state,
        &mut undo,
        LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_MARCH),
        },
    );
    apply_action(
        &mut state,
        &mut undo,
        LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_SPACE_BENDING),
        },
    );
    apply_action(
        &mut state,
        &mut undo,
        LegalAction::PlayCardPowered {
            hand_index: 0,
            card_id: CardId::from(CARD_TOME_OF_ALL_SPELLS),
            mana_color: None,
        },
    );
    assert!(
        state.players[0]
            .removed_cards
            .contains(&CardId::from(CARD_TOME_OF_ALL_SPELLS)),
        "Tome of All Spells powered must already be removed from play_area"
    );
    // Discard Determination (index 0) and select Space Bending (index 0 -> Time Bending).
    apply_action(
        &mut state,
        &mut undo,
        LegalAction::ResolveTomeOfAllSpells { selection_index: 0 },
    );
    apply_action(
        &mut state,
        &mut undo,
        LegalAction::ResolveTomeOfAllSpells { selection_index: 0 },
    );
    assert_eq!(
        time_bending_modifier_source(&state),
        Some(&ModifierSource::Card {
            card_id: CardId::from(CARD_TOME_OF_ALL_SPELLS),
            player_id: state.players[0].id.clone(),
        })
    );

    apply_action(&mut state, &mut undo, LegalAction::EndTurn);

    let player = &state.players[0];
    assert!(player.flags.contains(PlayerFlags::IS_TIME_BENT_TURN));
    assert!(
        player.time_bending_set_aside_cards.is_empty(),
        "Destroyed Tome of All Spells must not set aside another play-area card"
    );
    assert_eq!(
        player.hand,
        vec![CardId::from(CARD_MARCH), CardId::from(CARD_SPACE_BENDING)]
    );
}

fn apply_action_for(
    state: &mut GameState,
    undo: &mut UndoStack,
    player_idx: usize,
    action: LegalAction,
) {
    let legal = enumerate_legal_actions_with_undo(state, player_idx, undo);
    assert!(
        legal.actions.contains(&action),
        "{action:?} not in {:?}",
        legal.actions
    );
    apply_legal_action(state, undo, player_idx, &action, legal.epoch).unwrap();
}

fn setup_mana_overload_turn(
    multiplayer: bool,
    color_choice_idx: usize,
) -> (GameState, UndoStack, usize) {
    let mut state = if multiplayer {
        create_two_player_game(42, Hero::Tovak, Hero::Arythea)
    } else {
        create_solo_game(42, Hero::Tovak)
    };
    state.round_phase = RoundPhase::PlayerTurns;
    state.source.dice.clear();
    state.players[0]
        .skills
        .push(SkillId::from(SKILL_TOVAK_MANA_OVERLOAD));
    state.players[0].hand = vec![CardId::from(CARD_MARCH)];
    state.players[0].deck = vec![CardId::from(CARD_MARCH); 6];
    let mut undo = UndoStack::new();

    // Activate Mana Overload on Tovak's turn, then end turn so the solo next-turn
    // or multiplayer rival window opens.
    apply_action_for(
        &mut state,
        &mut undo,
        0,
        LegalAction::UseSkill {
            skill_id: SkillId::from(SKILL_TOVAK_MANA_OVERLOAD),
        },
    );
    apply_action_for(
        &mut state,
        &mut undo,
        0,
        LegalAction::ResolveChoice {
            choice_index: color_choice_idx,
        },
    );
    apply_action_for(
        &mut state,
        &mut undo,
        0,
        LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_MARCH),
        },
    );
    apply_action_for(&mut state, &mut undo, 0, LegalAction::EndTurn);

    let active_idx = if multiplayer { 1 } else { 0 };
    state.source.dice.clear();
    state.players[active_idx].crystals = Default::default();
    state.players[active_idx].pure_mana.clear();
    state.players[active_idx].discard.clear();
    if multiplayer {
        state.players[0].hand.clear();
    }
    assert_eq!(state.interactive_skill_center.len(), 1);
    (state, undo, active_idx)
}

fn give_token_to(state: &mut GameState, player_idx: usize, color: ManaColor) {
    state.players[player_idx].pure_mana.push(ManaToken {
        color,
        source: ManaTokenSource::Effect,
        cannot_power_spells: false,
    });
}

fn run_offering_then_mist_form_case(
    multiplayer: bool,
    extra_red_crystal: bool,
    extra_red_discard: bool,
) {
    let (mut state, mut undo, pidx) = setup_mana_overload_turn(multiplayer, 0); // Red
    give_token_to(&mut state, pidx, ManaColor::Red);
    if extra_red_crystal {
        state.players[pidx].crystals.red = 1;
    }
    state.offers.spells = vec![CardId::from(CARD_OFFERING), CardId::from(CARD_MIST_FORM)];
    let mut hand = vec![CARD_MAXIMAL_EFFECT, CARD_MAGIC_TALENT, CARD_RAGE];
    if extra_red_discard {
        hand.push(CARD_THREATEN);
    }
    hand.extend([CARD_STAMINA, CARD_DETERMINATION]);
    state.players[pidx].hand = hand.into_iter().map(CardId::from).collect();

    apply_action_for(
        &mut state,
        &mut undo,
        pidx,
        LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_MAXIMAL_EFFECT),
        },
    );
    apply_action_for(
        &mut state,
        &mut undo,
        pidx,
        LegalAction::ResolveMaximalEffect { hand_index: 0 },
    );

    if extra_red_discard {
        assert!(matches!(
            state.players[pidx].pending.active,
            Some(ActivePending::Choice(PendingChoice {
                resolution: ChoiceResolution::MagicTalentDiscardSelect { .. },
                ..
            }))
        ));
        // Index 0 = Rage (Red).
        apply_action_for(
            &mut state,
            &mut undo,
            pidx,
            LegalAction::ResolveChoice { choice_index: 0 },
        );
    }

    if extra_red_crystal {
        assert!(matches!(
            state.players[pidx].pending.active,
            Some(ActivePending::Choice(PendingChoice {
                resolution: ChoiceResolution::ManaSourceSelect { basic: true, ref payments, .. },
                ..
            })) if payments.len() == 2
        ));
        // Index 0 = Red token.
        apply_action_for(
            &mut state,
            &mut undo,
            pidx,
            LegalAction::ResolveChoice { choice_index: 0 },
        );
    }

    assert!(matches!(
        state.players[pidx].pending.active,
        Some(ActivePending::Choice(PendingChoice {
            resolution: ChoiceResolution::DiscardForCrystalSelect { optional: true, .. },
            ..
        }))
    ));

    if extra_red_discard {
        // Discard Threaten (index 1) so no Red card remains for copy #2.
        apply_action_for(
            &mut state,
            &mut undo,
            pidx,
            LegalAction::ResolveChoice { choice_index: 1 },
        );
    }
    // Discard Stamina (Blue, index 1; index 0 is Skip) for a Blue crystal.
    apply_action_for(
        &mut state,
        &mut undo,
        pidx,
        LegalAction::ResolveChoice { choice_index: 1 },
    );
    assert_eq!(state.players[pidx].crystals.blue, 1);

    while matches!(
        state.players[pidx].pending.active,
        Some(ActivePending::Choice(PendingChoice {
            resolution: ChoiceResolution::DiscardForCrystalSelect { optional: true, .. },
            ..
        }))
    ) {
        apply_action_for(
            &mut state,
            &mut undo,
            pidx,
            LegalAction::ResolveChoice { choice_index: 0 },
        );
    }

    assert_eq!(
        state.players[pidx].move_points, 4,
        "Red Mana Overload from Offering must not apply +4 Move to Blue Mist Form in copy #2"
    );
    assert_eq!(
        state.interactive_skill_center.len(),
        1,
        "Red Mana Overload must remain unconsumed in interactive_skill_center"
    );
    assert!(state.players[pidx].pending.mana_overload.is_none());
}

#[test]
fn maximal_effect_magic_talent_forced_offering_does_not_leak_mana_overload_to_next_copy() {
    run_offering_then_mist_form_case(false, false, false);
}

#[test]
fn maximal_effect_magic_talent_offering_parity_explicit_paths_and_multiplayer() {
    for multiplayer in [false, true] {
        run_offering_then_mist_form_case(multiplayer, false, false);
        run_offering_then_mist_form_case(multiplayer, true, false);
        run_offering_then_mist_form_case(multiplayer, false, true);
    }
}

#[test]
fn maximal_effect_magic_talent_forced_mind_read_does_not_leak_mana_overload() {
    for multiplayer in [false, true] {
        let (mut state, mut undo, pidx) = setup_mana_overload_turn(multiplayer, 3); // White
        give_token_to(&mut state, pidx, ManaColor::White);
        state.offers.spells = vec![CardId::from(CARD_MIND_READ), CardId::from(CARD_MIST_FORM)];
        state.players[pidx].hand = [
            CARD_MAXIMAL_EFFECT,
            CARD_MAGIC_TALENT,
            CARD_PROMISE,
            CARD_DETERMINATION,
        ]
        .into_iter()
        .map(CardId::from)
        .collect();

        apply_action_for(
            &mut state,
            &mut undo,
            pidx,
            LegalAction::PlayCardBasic {
                hand_index: 0,
                card_id: CardId::from(CARD_MAXIMAL_EFFECT),
            },
        );
        apply_action_for(
            &mut state,
            &mut undo,
            pidx,
            LegalAction::ResolveMaximalEffect { hand_index: 0 },
        );
        assert!(matches!(
            state.players[pidx].pending.active,
            Some(ActivePending::Choice(PendingChoice {
                resolution: ChoiceResolution::MindReadColorSelect { .. },
                ..
            }))
        ));

        // Choose Blue crystal (index 1) so copy #2 casts Mist Form via Determination.
        apply_action_for(
            &mut state,
            &mut undo,
            pidx,
            LegalAction::ResolveChoice { choice_index: 1 },
        );

        assert_eq!(state.players[pidx].move_points, 4);
        assert_eq!(state.interactive_skill_center.len(), 1);
        assert!(state.players[pidx].pending.mana_overload.is_none());
    }
}

#[test]
fn maximal_effect_magic_talent_forced_meditation_does_not_leak_mana_overload() {
    let (mut state, mut undo, pidx) = setup_mana_overload_turn(false, 2); // Green
    give_token_to(&mut state, pidx, ManaColor::Green);
    state.players[pidx].discard = vec![CardId::from(CARD_MARCH)];
    state.offers.spells = vec![CardId::from(CARD_MEDITATION)];
    state.players[pidx].hand = vec![CardId::from(CARD_MARCH)];

    // Trailing GainMove(2) stands in for copy #2: if Meditation leaked Green
    // PendingManaOverload through pending.continuation, it would grant 6 instead of 2.
    let mut queue = EffectQueue::new();
    queue.push(CardEffect::MagicTalentBasic, Some(CardId::from(CARD_MAGIC_TALENT)));
    queue.push(CardEffect::GainMove { amount: 2 }, Some(CardId::from(CARD_MARCH)));
    queue.drain_with_undo(&mut state, pidx, Some(&mut undo));

    assert!(matches!(
        state.players[pidx].pending.active,
        Some(ActivePending::Meditation(_))
    ));
    assert!(state.players[pidx].pending.continuation.is_empty());

    apply_action_for(
        &mut state,
        &mut undo,
        pidx,
        LegalAction::ResolveMeditation {
            selection_index: 0,
            place_on_top: Some(true),
        },
    );

    assert_eq!(state.players[pidx].meditation_hand_limit_bonus, 2);
    assert_eq!(state.players[pidx].move_points, 2);
    assert_eq!(state.interactive_skill_center.len(), 1);
    assert!(state.players[pidx].pending.mana_overload.is_none());
}

#[test]
fn maximal_effect_magic_talent_forced_flame_wall_does_not_pollute_mana_overload_bonus_select() {
    let (mut state, mut undo, pidx) = setup_mana_overload_turn(false, 0); // Red
    enter_test_combat(&mut state, CombatPhase::Attack, false);
    give_token_to(&mut state, pidx, ManaColor::Red);
    state.offers.spells = vec![CardId::from(CARD_FLAME_WALL)];
    state.players[pidx].hand = vec![CardId::from(CARD_RAGE)];

    // Trailing GainMove(2) stands in for copy #2: if it ran inside Flame Wall's open
    // PendingManaOverload, it would add a Move target and trigger ManaOverloadBonusSelect.
    let mut queue = EffectQueue::new();
    queue.push(CardEffect::MagicTalentBasic, Some(CardId::from(CARD_MAGIC_TALENT)));
    queue.push(CardEffect::GainMove { amount: 2 }, Some(CardId::from(CARD_MARCH)));
    queue.drain_with_undo(&mut state, pidx, Some(&mut undo));

    assert!(matches!(
        state.players[pidx].pending.active,
        Some(ActivePending::Choice(PendingChoice {
            resolution: ChoiceResolution::Standard,
            ..
        }))
    ));

    // Choose Attack 5 Fire (index 0); Overload applies only to Flame Wall (5 + 4 = 9)
    // and finalizes before trailing GainMove(2), with no ManaOverloadBonusSelect.
    apply_action_for(
        &mut state,
        &mut undo,
        pidx,
        LegalAction::ResolveChoice { choice_index: 0 },
    );

    assert!(state.players[pidx].pending.active.is_none());
    assert_eq!(state.players[pidx].combat_accumulator.attack.normal, 9);
    assert_eq!(
        state.players[pidx]
            .combat_accumulator
            .attack
            .normal_elements
            .fire,
        9
    );
    assert_eq!(state.players[pidx].move_points, 2);
    assert!(state.interactive_skill_center.is_empty());
    assert!(state.players[pidx].pending.mana_overload.is_none());
}


