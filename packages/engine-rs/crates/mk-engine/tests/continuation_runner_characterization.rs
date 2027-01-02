//! Pre-swap characterization tests for the five effect-queue runner call sites (#1284).
//!
//! Each test locks in serialized `pending` JSON, enumerated legal actions, and undo
//! depth/checkpoint behavior before routing all hand-rolled queue drains through
//! `effect_queue::continuation`.

use mk_engine::{
    action_pipeline::apply_legal_action,
    combat::execute_enter_combat,
    legal_actions::enumerate_legal_actions_with_undo,
    setup::create_solo_game,
    undo::UndoStack,
};
use mk_types::{
    effect::CardEffect,
    enums::{CombatPhase, CombatType, Element, Hero, ManaColor, RoundPhase},
    ids::{CardId, EnemyTokenId, SkillId},
    legal_action::LegalAction,
    pending::{
        ActivePending, ChoiceResolution, ContinuationEntry, PeacefulMomentOption, PendingChoice,
        PendingQueue, SelectEnemyTemplate,
    },
    state::{GameState, MasterOfChaosState},
};
use serde_json::{json, Value};
use mk_data::cards::{
    CARD_MARCH, CARD_MAXIMAL_EFFECT, CARD_PEACEFUL_MOMENT, CARD_RAGE, CARD_STAMINA, CARD_WOUND,
};
use mk_data::enemies::{ENEMY_DIGGERS, ENEMY_PROWLERS};
use mk_data::enemy_piles::format_enemy_token_id;
use mk_data::skills::{SKILL_ARYTHEA_DARK_FIRE_MAGIC, SKILL_KRANG_MASTER_OF_CHAOS};

const ENEMY_0: &str = "enemy_0";
const ENEMY_1: &str = "enemy_1";

fn snapshot(state: &GameState, undo: &UndoStack) -> Value {
    json!({
        "pending": state.players[0].pending,
        "legal": enumerate_legal_actions_with_undo(state, 0, undo),
        "depth": undo.depth(),
        "checkpoint": undo.is_checkpoint_active(),
        "undo_available": undo.can_undo(),
    })
}

fn apply_enumerated(state: &mut GameState, undo: &mut UndoStack, action: &LegalAction) {
    let legal = enumerate_legal_actions_with_undo(state, 0, undo);
    assert!(
        legal.actions.contains(action),
        "expected {action:?} in {:?}",
        legal.actions
    );
    apply_legal_action(state, undo, 0, action, legal.epoch).unwrap();
}

fn assert_state_round_trips(state: &GameState) {
    let bytes = serde_json::to_vec(state).unwrap();
    let restored: GameState = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(
        serde_json::to_value(&restored).unwrap(),
        serde_json::to_value(state).unwrap(),
    );
}

fn setup_combat(hero: Hero, enemies: &[(&str, u32)], phase: CombatPhase) -> GameState {
    let mut state = create_solo_game(42, hero);
    state.round_phase = RoundPhase::PlayerTurns;
    let enemy_tokens: Vec<EnemyTokenId> = enemies
        .iter()
        .map(|&(enemy_id, copy)| EnemyTokenId::from(format_enemy_token_id(enemy_id, copy)))
        .collect();
    execute_enter_combat(&mut state, 0, &enemy_tokens, false, None, Default::default()).unwrap();
    state.combat.as_mut().unwrap().phase = phase;
    state
}

#[test]
fn maximal_effect_thrown_card_pending_characterization() {
    let mut state = setup_combat(Hero::Arythea, &[(ENEMY_PROWLERS, 1)], CombatPhase::Attack);
    state.players[0].hand = vec![CardId::from(CARD_MAXIMAL_EFFECT), CardId::from(CARD_RAGE)];
    let mut undo = UndoStack::new();

    apply_enumerated(
        &mut state,
        &mut undo,
        &LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_MAXIMAL_EFFECT),
        },
    );
    apply_enumerated(
        &mut state,
        &mut undo,
        &LegalAction::ResolveMaximalEffect { hand_index: 0 },
    );

    assert_state_round_trips(&state);

    let rage_basic = mk_data::cards::get_card(CARD_RAGE).unwrap().basic_effect.clone();
    let expected_pending = PendingQueue {
        active: Some(ActivePending::Choice(PendingChoice {
            card_id: Some(CardId::from(CARD_RAGE)),
            skill_id: None,
            unit_instance_id: None,
            options: vec![
                CardEffect::GainAttack {
                    amount: 2,
                    combat_type: CombatType::Melee,
                    element: Element::Physical,
                },
                CardEffect::GainBlock {
                    amount: 2,
                    element: Element::Physical,
                },
            ],
            continuation: vec![
                ContinuationEntry {
                    effect: rage_basic.clone(),
                    source_card_id: Some(CardId::from(CARD_RAGE)),
                },
                ContinuationEntry {
                    effect: rage_basic,
                    source_card_id: Some(CardId::from(CARD_RAGE)),
                },
            ],
            movement_bonus_applied: false,
            resolution: ChoiceResolution::Standard,
        })),
        deferred: Default::default(),
        continuation: Vec::new(),
        movement_bonus_applied: false,
        stashed_turn_start_pending: None,
        mana_overload: None,
    };

    assert_eq!(
        snapshot(&state, &undo),
        json!({
            "pending": expected_pending,
            "legal": {
                "actions": [
                    LegalAction::ResolveChoice { choice_index: 0 },
                    LegalAction::Undo,
                ],
                "epoch": state.action_epoch,
                "player_idx": 0,
            },
            "depth": 2,
            "checkpoint": false,
            "undo_available": true,
        }),
    );
}

#[test]
fn generic_skill_choice_characterization() {
    let mut state = create_solo_game(42, Hero::Arythea);
    state.round_phase = RoundPhase::PlayerTurns;
    state.players[0].skills = vec![SkillId::from(SKILL_ARYTHEA_DARK_FIRE_MAGIC)];
    let mut undo = UndoStack::new();

    apply_enumerated(
        &mut state,
        &mut undo,
        &LegalAction::UseSkill {
            skill_id: SkillId::from(SKILL_ARYTHEA_DARK_FIRE_MAGIC),
        },
    );

    assert_state_round_trips(&state);

    let expected_pending = PendingQueue {
        active: Some(ActivePending::Choice(PendingChoice {
            card_id: None,
            skill_id: Some(SkillId::from(SKILL_ARYTHEA_DARK_FIRE_MAGIC)),
            unit_instance_id: None,
            options: vec![
                CardEffect::GainMana {
                    color: ManaColor::Red,
                    amount: 1,
                },
                CardEffect::GainMana {
                    color: ManaColor::Black,
                    amount: 1,
                },
            ],
            continuation: Vec::new(),
            movement_bonus_applied: false,
            resolution: ChoiceResolution::Standard,
        })),
        deferred: Default::default(),
        continuation: Vec::new(),
        movement_bonus_applied: false,
        stashed_turn_start_pending: None,
        mana_overload: None,
    };

    assert_eq!(
        snapshot(&state, &undo),
        json!({
            "pending": expected_pending,
            "legal": {
                "actions": [
                    LegalAction::ResolveChoice { choice_index: 0 },
                    LegalAction::ResolveChoice { choice_index: 1 },
                    LegalAction::Undo,
                ],
                "epoch": state.action_epoch,
                "player_idx": 0,
            },
            "depth": 1,
            "checkpoint": false,
            "undo_available": true,
        }),
    );
}

#[test]
fn master_of_chaos_gold_choice_characterization() {
    let mut state = setup_combat(Hero::Krang, &[(ENEMY_PROWLERS, 1)], CombatPhase::Attack);
    state.players[0].skills = vec![SkillId::from(SKILL_KRANG_MASTER_OF_CHAOS)];
    state.players[0].master_of_chaos_state = Some(MasterOfChaosState {
        position: ManaColor::Red,
        free_rotate_available: false,
    });
    let mut undo = UndoStack::new();

    apply_enumerated(
        &mut state,
        &mut undo,
        &LegalAction::UseSkill {
            skill_id: SkillId::from(SKILL_KRANG_MASTER_OF_CHAOS),
        },
    );

    assert_state_round_trips(&state);

    let expected_pending = PendingQueue {
        active: Some(ActivePending::Choice(PendingChoice {
            card_id: None,
            skill_id: Some(SkillId::from(SKILL_KRANG_MASTER_OF_CHAOS)),
            unit_instance_id: None,
            options: vec![
                CardEffect::GainBlock {
                    amount: 3,
                    element: Element::Physical,
                },
                CardEffect::GainAttack {
                    amount: 1,
                    combat_type: CombatType::Ranged,
                    element: Element::ColdFire,
                },
                CardEffect::GainAttack {
                    amount: 2,
                    combat_type: CombatType::Melee,
                    element: Element::Physical,
                },
            ],
            continuation: Vec::new(),
            movement_bonus_applied: false,
            resolution: ChoiceResolution::MasterOfChaosGoldChoice,
        })),
        deferred: Default::default(),
        continuation: Vec::new(),
        movement_bonus_applied: false,
        stashed_turn_start_pending: None,
        mana_overload: None,
    };

    assert_eq!(
        snapshot(&state, &undo),
        json!({
            "pending": expected_pending,
            "legal": {
                "actions": [
                    LegalAction::ResolveChoice { choice_index: 1 },
                    LegalAction::ResolveChoice { choice_index: 2 },
                    LegalAction::Undo,
                ],
                "epoch": state.action_epoch,
                "player_idx": 0,
            },
            "depth": 1,
            "checkpoint": false,
            "undo_available": true,
        }),
    );
}

#[test]
fn select_combat_enemy_with_continuation_characterization() {
    let mut state = setup_combat(
        Hero::Arythea,
        &[(ENEMY_PROWLERS, 1), (ENEMY_DIGGERS, 1)],
        CombatPhase::RangedSiege,
    );
    let choice_options = vec![
        CardEffect::GainMana {
            color: ManaColor::Red,
            amount: 1,
        },
        CardEffect::GainMana {
            color: ManaColor::Blue,
            amount: 1,
        },
    ];
    let trailing_move = ContinuationEntry {
        effect: CardEffect::GainMove { amount: 2 },
        source_card_id: Some(CardId::from(CARD_STAMINA)),
    };
    state.players[0].pending.active = Some(ActivePending::SelectCombatEnemy {
        unit_instance_id: None,
        card_id: None,
        unit_mana_cost: None,
        eligible_enemy_ids: vec![ENEMY_0.to_string(), ENEMY_1.to_string()],
        template: SelectEnemyTemplate {
            armor_change: -1,
            armor_minimum: 1,
            ..SelectEnemyTemplate::new()
        },
        continuation: vec![
            ContinuationEntry {
                effect: CardEffect::Choice {
                    options: choice_options.clone(),
                },
                source_card_id: Some(CardId::from(CARD_MARCH)),
            },
            trailing_move.clone(),
        ],
    });
    let mut undo = UndoStack::new();

    apply_enumerated(
        &mut state,
        &mut undo,
        &LegalAction::ResolveChoice { choice_index: 0 },
    );

    assert_state_round_trips(&state);

    let expected_pending = PendingQueue {
        active: Some(ActivePending::Choice(PendingChoice {
            card_id: Some(CardId::from(CARD_MARCH)),
            skill_id: None,
            unit_instance_id: None,
            options: choice_options,
            continuation: vec![trailing_move],
            movement_bonus_applied: false,
            resolution: ChoiceResolution::Standard,
        })),
        deferred: Default::default(),
        continuation: Vec::new(),
        movement_bonus_applied: false,
        stashed_turn_start_pending: None,
        mana_overload: None,
    };

    assert_eq!(
        snapshot(&state, &undo),
        json!({
            "pending": expected_pending,
            "legal": {
                "actions": [
                    LegalAction::ResolveChoice { choice_index: 0 },
                    LegalAction::ResolveChoice { choice_index: 1 },
                    LegalAction::Undo,
                ],
                "epoch": state.action_epoch,
                "player_idx": 0,
            },
            "depth": 1,
            "checkpoint": false,
            "undo_available": true,
        }),
    );
}

#[test]
fn select_combat_enemy_draw_continuation_sets_undo_checkpoint() {
    let mut state = setup_combat(
        Hero::Arythea,
        &[(ENEMY_PROWLERS, 1), (ENEMY_DIGGERS, 1)],
        CombatPhase::RangedSiege,
    );
    state.players[0].pending.active = Some(ActivePending::SelectCombatEnemy {
        unit_instance_id: None,
        card_id: None,
        unit_mana_cost: None,
        eligible_enemy_ids: vec![ENEMY_0.to_string(), ENEMY_1.to_string()],
        template: SelectEnemyTemplate {
            armor_change: -1,
            armor_minimum: 1,
            ..SelectEnemyTemplate::new()
        },
        continuation: vec![ContinuationEntry {
            effect: CardEffect::DrawCards { count: 1 },
            source_card_id: Some(CardId::from(CARD_MARCH)),
        }],
    });
    let mut undo = UndoStack::new();
    undo.save(&state);

    apply_enumerated(
        &mut state,
        &mut undo,
        &LegalAction::ResolveChoice { choice_index: 0 },
    );

    assert!(state.players[0].pending.active.is_none());
    assert_eq!(undo.depth(), 0);
    assert!(undo.is_checkpoint_active());
}

#[test]
fn peaceful_moment_conversion_characterization() {
    let mut state = create_solo_game(42, Hero::Arythea);
    state.round_phase = RoundPhase::PlayerTurns;
    state.players[0].hand = vec![
        CardId::from(CARD_PEACEFUL_MOMENT),
        CardId::from(CARD_WOUND),
        CardId::from(CARD_WOUND),
    ];
    let mut undo = UndoStack::new();

    apply_enumerated(
        &mut state,
        &mut undo,
        &LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_PEACEFUL_MOMENT),
        },
    );
    apply_enumerated(&mut state, &mut undo, &LegalAction::BeginPeacefulMomentHealing);

    assert_state_round_trips(&state);

    let expected_pending = PendingQueue {
        active: Some(ActivePending::Choice(PendingChoice {
            card_id: None,
            skill_id: None,
            unit_instance_id: None,
            options: vec![CardEffect::Noop, CardEffect::Noop],
            continuation: Vec::new(),
            movement_bonus_applied: false,
            resolution: ChoiceResolution::PeacefulMomentConversion {
                influence_remaining: 3,
                allow_refresh: false,
                refreshed: false,
                option_map: vec![
                    PeacefulMomentOption::Done,
                    PeacefulMomentOption::HealWound,
                ],
            },
        })),
        deferred: Default::default(),
        continuation: Vec::new(),
        movement_bonus_applied: false,
        stashed_turn_start_pending: None,
        mana_overload: None,
    };

    assert_eq!(
        snapshot(&state, &undo),
        json!({
            "pending": expected_pending,
            "legal": {
                "actions": [
                    LegalAction::ResolveChoice { choice_index: 0 },
                    LegalAction::ResolveChoice { choice_index: 1 },
                    LegalAction::Undo,
                ],
                "epoch": state.action_epoch,
                "player_idx": 0,
            },
            "depth": 2,
            "checkpoint": false,
            "undo_available": true,
        }),
    );
}
