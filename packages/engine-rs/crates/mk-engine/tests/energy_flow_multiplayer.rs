//! Integration tests for multiplayer rival unit spending on Energy Flow / Energy Steal (#1760).

use mk_data::cards::{CARD_ENERGY_FLOW, CARD_MAGIC_TALENT, CARD_MARCH};
use mk_data::scenarios::{full_conquest_4p_teams, SCENARIO_FULL_CONQUEST_4P_TEAMS};
use mk_data::units::{
    UNIT_ALTEM_GUARDIANS, UNIT_ALTEM_MAGES, UNIT_FIRE_MAGES, UNIT_PEASANTS, UNIT_SHOCKTROOPS,
    UNIT_UTEM_GUARDSMEN,
};
use mk_engine::{
    action_pipeline::apply_legal_action,
    client_state::to_client_state,
    effect_queue::{resolve_pending_choice, DrainResult, EffectQueue, ResolveChoiceError},
    legal_actions::enumerate_legal_actions_with_undo,
    setup::{
        create_multiplayer_game, create_two_player_game, try_create_multiplayer_game_with_teams,
    },
    undo::UndoStack,
};
use mk_types::{
    effect::CardEffect,
    enums::{Hero, ManaColor, RoundPhase, Team, TimeOfDay, UnitState},
    events::GameEvent,
    ids::{CardId, UnitId, UnitInstanceId},
    legal_action::LegalAction,
    pending::{ActivePending, ChoiceResolution, ContinuationEntry, PendingChoice},
    state::{GameState, ManaToken, ManaTokenSource, PlayerFlags, PlayerUnit},
};

const INST_P0_U0: &str = "p0_u0";
const INST_P0_U1: &str = "p0_u1";
const INST_P0_L4: &str = "p0_l4";
const INST_P1_U0: &str = "p1_u0";
const INST_P1_L1: &str = "p1_l1";
const INST_P1_L2: &str = "p1_l2";
const INST_P1_L3: &str = "p1_l3";
const INST_P1_L4: &str = "p1_l4";
const INST_P1_HEALTHY: &str = "p1_healthy";
const INST_P1_WOUNDED: &str = "p1_wounded";
const INST_P1_BONDS: &str = "p1_bonds";
const INST_P2_U0: &str = "p2_u0";
const INST_P2_SPENT: &str = "p2_spent";
const INST_P2_L3: &str = "p2_l3";
const INST_P3_U0: &str = "p3_u0";

fn make_unit(
    instance_id: &str,
    unit_id: &str,
    level: u8,
    state: UnitState,
    wounded: bool,
) -> PlayerUnit {
    PlayerUnit {
        instance_id: UnitInstanceId::from(instance_id),
        unit_id: UnitId::from(unit_id),
        level,
        state,
        wounded,
        poisoned: false,
        used_resistance_this_combat: false,
        used_ability_indices: Vec::new(),
        mana_token: None,
    }
}

fn give_mana_token(state: &mut GameState, player_idx: usize, color: ManaColor) {
    state.players[player_idx].pure_mana.push(ManaToken {
        color,
        source: ManaTokenSource::Effect,
        cannot_power_spells: false,
    });
}

fn install_choice(
    state: &mut GameState,
    player_idx: usize,
    card_id: Option<CardId>,
    drain: DrainResult,
) {
    let DrainResult::NeedsChoice {
        options,
        continuation,
        resolution,
    } = drain
    else {
        panic!("expected DrainResult::NeedsChoice");
    };
    state.players[player_idx].pending.active = Some(ActivePending::Choice(PendingChoice {
        card_id,
        skill_id: None,
        unit_instance_id: None,
        options,
        continuation: continuation
            .into_iter()
            .map(|q| ContinuationEntry {
                effect: q.effect,
                source_card_id: q.source_card_id,
            })
            .collect(),
        movement_bonus_applied: false,
        resolution,
    }));
}

fn choice_options(state: &GameState, player_idx: usize) -> Vec<String> {
    let client = to_client_state(state, &state.players[player_idx].id);
    client.players[player_idx]
        .pending
        .as_ref()
        .expect("expected pending choice")
        .options
        .clone()
}

fn resolve_choice_action(
    state: &mut GameState,
    undo: &mut UndoStack,
    player_idx: usize,
    choice_index: usize,
) -> Vec<GameEvent> {
    let legal = enumerate_legal_actions_with_undo(state, player_idx, undo);
    let action = LegalAction::ResolveChoice { choice_index };
    assert!(
        legal.actions.contains(&action),
        "expected ResolveChoice({choice_index}) to be legal"
    );
    apply_legal_action(state, undo, player_idx, &action, legal.epoch)
        .unwrap()
        .events
}

#[test]
fn energy_flow_basic_2p_prompts_rival_unit_spending() {
    let mut state = create_two_player_game(42, Hero::Arythea, Hero::Tovak);
    state.round_phase = RoundPhase::PlayerTurns;
    state.current_player_index = 0;
    state.turn_order = vec![state.players[0].id.clone(), state.players[1].id.clone()];
    state.source.dice.clear();
    state.players[0].hand = vec![CardId::from(CARD_ENERGY_FLOW)];
    give_mana_token(&mut state, 0, ManaColor::Green);
    state.players[0]
        .units
        .push(make_unit(INST_P0_U0, UNIT_PEASANTS, 1, UnitState::Spent, false));
    state.players[1]
        .units
        .push(make_unit(INST_P1_U0, UNIT_UTEM_GUARDSMEN, 2, UnitState::Ready, false));

    let mut undo = UndoStack::new();
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let play = LegalAction::PlayCardBasic {
        hand_index: 0,
        card_id: CardId::from(CARD_ENERGY_FLOW),
    };
    assert!(legal.actions.contains(&play));
    apply_legal_action(&mut state, &mut undo, 0, &play, legal.epoch).unwrap();

    // Caster's sole spent unit auto-readies, then a choice must be installed for the rival's unit.
    assert_eq!(state.players[0].units[0].state, UnitState::Ready);
    assert_eq!(
        choice_options(&state, 0),
        vec!["Skip", &format!("Spend {UNIT_UTEM_GUARDSMEN} (Tovak)")]
    );

    let skipped = {
        let mut s = state.clone();
        let mut u = undo.clone();
        resolve_choice_action(&mut s, &mut u, 0, 0);
        s
    };
    assert_eq!(skipped.players[1].units[0].state, UnitState::Ready);
    assert!(skipped.players[0].pending.active.is_none());

    resolve_choice_action(&mut state, &mut undo, 0, 1);
    assert_eq!(state.players[1].units[0].state, UnitState::Spent);
    assert!(state.players[0].pending.active.is_none());
}

#[test]
fn energy_flow_and_steal_enforce_level_boundaries_while_caster_can_ready_level_4() {
    let setup = |powered: bool| {
        let mut state = create_two_player_game(42, Hero::Arythea, Hero::Tovak);
        state.round_phase = RoundPhase::PlayerTurns;
        state.current_player_index = 0;
        state.turn_order = vec![state.players[0].id.clone(), state.players[1].id.clone()];
        state.source.dice.clear();
        state.players[0].hand = vec![CardId::from(CARD_ENERGY_FLOW)];
        give_mana_token(&mut state, 0, ManaColor::Green);
        if powered {
            state.time_of_day = TimeOfDay::Night;
            give_mana_token(&mut state, 0, ManaColor::Black);
        }
        // Caster's own Spent + Wounded Level IV unit MUST be eligible to ready (and heal on Energy Steal).
        state.players[0].units.push(make_unit(
            INST_P0_L4,
            UNIT_ALTEM_GUARDIANS,
            4,
            UnitState::Spent,
            true,
        ));
        // Rival holds Ready Level I, II, III, and IV units.
        state.players[1].units.push(make_unit(
            INST_P1_L1,
            UNIT_PEASANTS,
            1,
            UnitState::Ready,
            false,
        ));
        state.players[1].units.push(make_unit(
            INST_P1_L2,
            UNIT_UTEM_GUARDSMEN,
            2,
            UnitState::Ready,
            false,
        ));
        state.players[1].units.push(make_unit(
            INST_P1_L3,
            UNIT_FIRE_MAGES,
            3,
            UnitState::Ready,
            false,
        ));
        state.players[1].units.push(make_unit(
            INST_P1_L4,
            UNIT_ALTEM_MAGES,
            4,
            UnitState::Ready,
            false,
        ));
        state
    };

    // Basic Energy Flow: rival max level II, caster Level IV readied but stays wounded.
    let mut basic = setup(false);
    let mut undo = UndoStack::new();
    let legal = enumerate_legal_actions_with_undo(&basic, 0, &undo);
    apply_legal_action(
        &mut basic,
        &mut undo,
        0,
        &LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_ENERGY_FLOW),
        },
        legal.epoch,
    )
    .unwrap();
    assert_eq!(basic.players[0].units[0].state, UnitState::Ready);
    assert!(basic.players[0].units[0].wounded);
    assert!(basic.players[0].units_healed_this_turn.is_empty());
    assert_eq!(
        choice_options(&basic, 0),
        vec![
            "Skip".to_string(),
            format!("Spend {UNIT_PEASANTS} (Tovak)"),
            format!("Spend {UNIT_UTEM_GUARDSMEN} (Tovak)"),
        ]
    );
    match &basic.players[0].pending.active {
        Some(ActivePending::Choice(PendingChoice {
            resolution:
                ChoiceResolution::EnergyFlowSpendRivalUnit {
                    eligible_unit_indices,
                    max_level,
                    ..
                },
            ..
        })) => {
            assert_eq!(*eligible_unit_indices, vec![0, 1]);
            assert_eq!(*max_level, 2);
        }
        _ => panic!("expected EnergyFlowSpendRivalUnit"),
    }

    // Powered Energy Steal: rival max level III (Level IV still immune), caster Level IV readied & healed.
    let mut powered = setup(true);
    let mut undo = UndoStack::new();
    let legal = enumerate_legal_actions_with_undo(&powered, 0, &undo);
    apply_legal_action(
        &mut powered,
        &mut undo,
        0,
        &LegalAction::PlayCardPowered {
            hand_index: 0,
            card_id: CardId::from(CARD_ENERGY_FLOW),
            mana_color: Some(mk_types::enums::BasicManaColor::Green),
        },
        legal.epoch,
    )
    .unwrap();
    assert_eq!(powered.players[0].units[0].state, UnitState::Ready);
    assert!(!powered.players[0].units[0].wounded);
    assert_eq!(
        powered.players[0].units_healed_this_turn,
        vec![UnitInstanceId::from(INST_P0_L4)]
    );
    assert_eq!(
        choice_options(&powered, 0),
        vec![
            "Skip".to_string(),
            format!("Spend {UNIT_PEASANTS} (Tovak)"),
            format!("Spend {UNIT_UTEM_GUARDSMEN} (Tovak)"),
            format!("Spend {UNIT_FIRE_MAGES} (Tovak)"),
        ]
    );
    match &powered.players[0].pending.active {
        Some(ActivePending::Choice(PendingChoice {
            resolution:
                ChoiceResolution::EnergyFlowSpendRivalUnit {
                    eligible_unit_indices,
                    max_level,
                    ..
                },
            ..
        })) => {
            assert_eq!(*eligible_unit_indices, vec![0, 1, 2]);
            assert_eq!(*max_level, 3);
        }
        _ => panic!("expected EnergyFlowSpendRivalUnit"),
    }

    // Pick Level III unit (index 3) and confirm Level IV remains Ready.
    resolve_choice_action(&mut powered, &mut undo, 0, 3);
    assert_eq!(powered.players[1].units[2].state, UnitState::Spent);
    assert_eq!(powered.players[1].units[3].state, UnitState::Ready);
}

#[test]
fn energy_flow_targets_wounded_and_bonds_of_loyalty_rival_units_with_distinct_labels() {
    let mut state = create_two_player_game(42, Hero::Arythea, Hero::Tovak);
    state.round_phase = RoundPhase::PlayerTurns;
    state.current_player_index = 0;
    state.turn_order = vec![state.players[0].id.clone(), state.players[1].id.clone()];
    state.players[0]
        .units
        .push(make_unit(INST_P0_U0, UNIT_PEASANTS, 1, UnitState::Spent, false));

    // Duplicate unit IDs: healthy vs wounded, plus a Bonds of Loyalty unit.
    state.players[1].units.push(make_unit(
        INST_P1_HEALTHY,
        UNIT_UTEM_GUARDSMEN,
        2,
        UnitState::Ready,
        false,
    ));
    state.players[1].units.push(make_unit(
        INST_P1_WOUNDED,
        UNIT_UTEM_GUARDSMEN,
        2,
        UnitState::Ready,
        true,
    ));
    state.players[1].units.push(make_unit(
        INST_P1_BONDS,
        UNIT_SHOCKTROOPS,
        2,
        UnitState::Ready,
        false,
    ));
    state.players[1].bonds_of_loyalty_unit_instance_id = Some(UnitInstanceId::from(INST_P1_BONDS));

    let mut queue = EffectQueue::new();
    queue.push(
        CardEffect::EnergyFlow { heal: false },
        Some(CardId::from(CARD_ENERGY_FLOW)),
    );
    let drain = queue.drain(&mut state, 0);
    install_choice(&mut state, 0, Some(CardId::from(CARD_ENERGY_FLOW)), drain);

    assert_eq!(
        choice_options(&state, 0),
        vec![
            "Skip".to_string(),
            format!("Spend {UNIT_UTEM_GUARDSMEN} (Tovak)"),
            format!("Spend {UNIT_UTEM_GUARDSMEN} (Tovak) [wounded]"),
            format!("Spend {UNIT_SHOCKTROOPS} (Tovak)"),
        ]
    );

    // Spend wounded unit: stays wounded when flipped to Spent.
    let mut spent_wounded = state.clone();
    resolve_pending_choice(&mut spent_wounded, 0, 2).unwrap();
    assert_eq!(spent_wounded.players[1].units[1].state, UnitState::Spent);
    assert!(spent_wounded.players[1].units[1].wounded);

    // Spend Bonds of Loyalty unit: binding stays intact when flipped to Spent.
    let mut spent_bonds = state.clone();
    resolve_pending_choice(&mut spent_bonds, 0, 3).unwrap();
    assert_eq!(spent_bonds.players[1].units[2].state, UnitState::Spent);
    assert_eq!(
        spent_bonds.players[1].bonds_of_loyalty_unit_instance_id,
        Some(UnitInstanceId::from(INST_P1_BONDS))
    );
}

#[test]
fn energy_flow_4p_2v2_teammate_skip_eliminated_auto_skip_continuation_and_undo() {
    let mut state = try_create_multiplayer_game_with_teams(
        42,
        &[Hero::Arythea, Hero::Tovak, Hero::Goldyx, Hero::Norowas],
        Some(&[Team::TeamA, Team::TeamA, Team::TeamB, Team::TeamB]),
        full_conquest_4p_teams(),
        SCENARIO_FULL_CONQUEST_4P_TEAMS,
    )
    .expect("valid 4p 2v2 game");
    state.round_phase = RoundPhase::PlayerTurns;
    state.current_player_index = 0;
    state.turn_order = state.players.iter().map(|p| p.id.clone()).collect();

    // P0 has 2 spent units; P1 (teammate) has Ready L1; P2 (eliminated) has Ready L1; P3 has Ready L2.
    state.players[0]
        .units
        .push(make_unit(INST_P0_U0, UNIT_PEASANTS, 1, UnitState::Spent, false));
    state.players[0]
        .units
        .push(make_unit(INST_P0_U1, UNIT_UTEM_GUARDSMEN, 2, UnitState::Spent, false));
    state.players[1]
        .units
        .push(make_unit(INST_P1_U0, UNIT_PEASANTS, 1, UnitState::Ready, false));
    state.players[2].flags.insert(PlayerFlags::ELIMINATED);
    state.players[2]
        .units
        .push(make_unit(INST_P2_U0, UNIT_PEASANTS, 1, UnitState::Ready, false));
    state.players[3]
        .units
        .push(make_unit(INST_P3_U0, UNIT_UTEM_GUARDSMEN, 2, UnitState::Ready, false));

    let mut queue = EffectQueue::new();
    queue.push(
        CardEffect::EnergyFlow { heal: false },
        Some(CardId::from(CARD_ENERGY_FLOW)),
    );
    queue.push(
        CardEffect::GainMove { amount: 2 },
        Some(CardId::from(CARD_ENERGY_FLOW)),
    );
    let drain = queue.drain(&mut state, 0);
    install_choice(&mut state, 0, Some(CardId::from(CARD_ENERGY_FLOW)), drain);

    let mut undo = UndoStack::new();
    // Step 1: P0 picks own unit index 1 (p0_u1).
    resolve_choice_action(&mut state, &mut undo, 0, 1);
    assert_eq!(state.players[0].units[0].state, UnitState::Spent);
    assert_eq!(state.players[0].units[1].state, UnitState::Ready);
    assert_eq!(
        choice_options(&state, 0),
        vec!["Skip", &format!("Spend {UNIT_PEASANTS} (Tovak)")]
    );
    assert_eq!(state.players[0].move_points, 0);

    // Step 2: P0 skips teammate P1 (choice_index 0); eliminated P2 is skipped automatically -> prompts P3.
    resolve_choice_action(&mut state, &mut undo, 0, 0);
    assert_eq!(state.players[1].units[0].state, UnitState::Ready);
    assert_eq!(state.players[2].units[0].state, UnitState::Ready);
    assert_eq!(
        choice_options(&state, 0),
        vec!["Skip", &format!("Spend {UNIT_UTEM_GUARDSMEN} (Norowas)")]
    );

    // Step 3: P0 spends P3's unit (choice_index 1) -> continuation GainMove(2) runs.
    resolve_choice_action(&mut state, &mut undo, 0, 1);
    assert_eq!(state.players[3].units[0].state, UnitState::Spent);
    assert_eq!(state.players[0].move_points, 2);
    assert!(state.players[0].pending.active.is_none());

    // Undo all 3 reversible ResolveChoice steps and verify P3's and P0's units restore cleanly.
    for _ in 0..3 {
        let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
        assert!(legal.actions.contains(&LegalAction::Undo));
        apply_legal_action(&mut state, &mut undo, 0, &LegalAction::Undo, legal.epoch).unwrap();
    }
    assert_eq!(state.players[0].units[0].state, UnitState::Spent);
    assert_eq!(state.players[0].units[1].state, UnitState::Spent);
    assert_eq!(state.players[1].units[0].state, UnitState::Ready);
    assert_eq!(state.players[2].units[0].state, UnitState::Ready);
    assert_eq!(state.players[3].units[0].state, UnitState::Ready);
    assert_eq!(state.players[0].move_points, 0);
}

#[test]
fn energy_flow_no_spent_caster_unit_skips_and_spares_rivals() {
    let mut state = create_two_player_game(42, Hero::Arythea, Hero::Tovak);
    state.round_phase = RoundPhase::PlayerTurns;
    state.current_player_index = 0;
    state.turn_order = vec![state.players[0].id.clone(), state.players[1].id.clone()];
    state.source.dice.clear();
    state.players[0].hand = vec![CardId::from(CARD_ENERGY_FLOW)];
    give_mana_token(&mut state, 0, ManaColor::Green);
    // Only a Ready + Wounded unit: "If you do" gate fails.
    state.players[0]
        .units
        .push(make_unit(INST_P0_U0, UNIT_PEASANTS, 1, UnitState::Ready, true));
    state.players[1]
        .units
        .push(make_unit(INST_P1_U0, UNIT_PEASANTS, 1, UnitState::Ready, false));

    let legal = enumerate_legal_actions_with_undo(&state, 0, &UndoStack::new());
    assert!(!legal.actions.contains(&LegalAction::PlayCardBasic {
        hand_index: 0,
        card_id: CardId::from(CARD_ENERGY_FLOW),
    }));

    let mut queue = EffectQueue::new();
    queue.push(CardEffect::EnergyFlow { heal: false }, None);
    let drain = queue.drain(&mut state, 0);
    assert!(matches!(drain, DrainResult::Complete));
    assert!(state.players[0].pending.active.is_none());
    assert_eq!(state.players[1].units[0].state, UnitState::Ready);
}

#[test]
fn energy_flow_uses_cyclic_turn_order_with_fallback_and_skips_empty_rivals() {
    let scenario = mk_data::scenarios::get_scenario(mk_data::scenarios::SCENARIO_FULL_CONQUEST_2P)
        .expect("scenario");
    let mut state = create_multiplayer_game(
        42,
        &[Hero::Arythea, Hero::Tovak, Hero::Goldyx],
        scenario,
        mk_data::scenarios::SCENARIO_FULL_CONQUEST_2P,
    );
    state.round_phase = RoundPhase::PlayerTurns;
    state.current_player_index = 1;
    state.turn_order = state.players.iter().map(|p| p.id.clone()).collect();
    state.players[0]
        .units
        .push(make_unit(INST_P0_U0, UNIT_PEASANTS, 1, UnitState::Ready, false));
    state.players[1]
        .units
        .push(make_unit(INST_P1_U0, UNIT_PEASANTS, 1, UnitState::Spent, false));
    state.players[2]
        .units
        .push(make_unit(INST_P2_U0, UNIT_PEASANTS, 1, UnitState::Ready, false));

    // Caster = P1, cyclic turn_order [P0, P1, P2] -> prompts P2 (Goldyx) first, then P0 (Arythea).
    let mut cyclic = state.clone();
    let mut q = EffectQueue::new();
    q.push(CardEffect::EnergyFlow { heal: false }, None);
    let drain = q.drain(&mut cyclic, 1);
    install_choice(&mut cyclic, 1, None, drain);
    assert_eq!(
        choice_options(&cyclic, 1),
        vec!["Skip", &format!("Spend {UNIT_PEASANTS} (Goldyx)")]
    );
    resolve_pending_choice(&mut cyclic, 1, 0).unwrap();
    assert_eq!(
        choice_options(&cyclic, 1),
        vec!["Skip", &format!("Spend {UNIT_PEASANTS} (Arythea)")]
    );

    // Fallback when turn_order is empty -> ascending player_idx: P0 first, then P2.
    let mut fallback = state.clone();
    fallback.turn_order.clear();
    let mut q = EffectQueue::new();
    q.push(CardEffect::EnergyFlow { heal: false }, None);
    let drain = q.drain(&mut fallback, 1);
    install_choice(&mut fallback, 1, None, drain);
    assert_eq!(
        choice_options(&fallback, 1),
        vec!["Skip", &format!("Spend {UNIT_PEASANTS} (Arythea)")]
    );
    resolve_pending_choice(&mut fallback, 1, 0).unwrap();
    assert_eq!(
        choice_options(&fallback, 1),
        vec!["Skip", &format!("Spend {UNIT_PEASANTS} (Goldyx)")]
    );

    // Skip rival with 0 eligible units (P2 holds only Spent L1 and Ready L3 on basic Energy Flow).
    let mut skip_ineligible = state;
    skip_ineligible.players[2].units.clear();
    skip_ineligible.players[2]
        .units
        .push(make_unit(INST_P2_SPENT, UNIT_PEASANTS, 1, UnitState::Spent, false));
    skip_ineligible.players[2]
        .units
        .push(make_unit(INST_P2_L3, UNIT_FIRE_MAGES, 3, UnitState::Ready, false));
    let mut q = EffectQueue::new();
    q.push(CardEffect::EnergyFlow { heal: false }, None);
    let drain = q.drain(&mut skip_ineligible, 1);
    install_choice(&mut skip_ineligible, 1, None, drain);
    assert_eq!(
        choice_options(&skip_ineligible, 1),
        vec!["Skip", &format!("Spend {UNIT_PEASANTS} (Arythea)")]
    );
}

#[test]
fn energy_flow_invalid_choice_index_returns_err_and_preserves_pending() {
    let mut state = create_two_player_game(42, Hero::Arythea, Hero::Tovak);
    state.round_phase = RoundPhase::PlayerTurns;
    state.current_player_index = 0;
    state.turn_order = vec![state.players[0].id.clone(), state.players[1].id.clone()];
    state.players[0]
        .units
        .push(make_unit(INST_P0_U0, UNIT_PEASANTS, 1, UnitState::Spent, false));
    state.players[0]
        .units
        .push(make_unit(INST_P0_U1, UNIT_UTEM_GUARDSMEN, 2, UnitState::Spent, false));
    state.players[1]
        .units
        .push(make_unit(INST_P1_U0, UNIT_PEASANTS, 1, UnitState::Ready, false));

    let mut q = EffectQueue::new();
    q.push(CardEffect::EnergyFlow { heal: false }, None);
    let drain = q.drain(&mut state, 0);
    install_choice(&mut state, 0, None, drain);

    // Out-of-bounds on EnergyFlowTarget
    assert_eq!(
        resolve_pending_choice(&mut state, 0, 2),
        Err(ResolveChoiceError::InvalidChoiceIndex)
    );
    assert!(matches!(
        state.players[0].pending.active,
        Some(ActivePending::Choice(PendingChoice {
            resolution: ChoiceResolution::EnergyFlowTarget { .. },
            ..
        }))
    ));

    // Valid target selection transitions to EnergyFlowSpendRivalUnit (len 2: Skip + 1 unit).
    resolve_pending_choice(&mut state, 0, 0).unwrap();
    assert_eq!(
        resolve_pending_choice(&mut state, 0, 2),
        Err(ResolveChoiceError::InvalidChoiceIndex)
    );
    assert!(matches!(
        state.players[0].pending.active,
        Some(ActivePending::Choice(PendingChoice {
            resolution: ChoiceResolution::EnergyFlowSpendRivalUnit { .. },
            ..
        }))
    ));
}

#[test]
fn energy_flow_cast_via_magic_talent_in_multiplayer_spends_rival_unit() {
    let mut state = create_two_player_game(42, Hero::Arythea, Hero::Tovak);
    state.round_phase = RoundPhase::PlayerTurns;
    state.time_of_day = TimeOfDay::Night;
    state.current_player_index = 0;
    state.turn_order = vec![state.players[0].id.clone(), state.players[1].id.clone()];
    state.source.dice.clear();
    state.offers.spells = vec![CardId::from(CARD_ENERGY_FLOW)];
    state.players[0].hand = vec![CardId::from(CARD_MAGIC_TALENT), CardId::from(CARD_MARCH)];
    give_mana_token(&mut state, 0, ManaColor::Green);
    give_mana_token(&mut state, 0, ManaColor::Black);
    state.players[0]
        .units
        .push(make_unit(INST_P0_U0, UNIT_PEASANTS, 1, UnitState::Spent, true));
    state.players[1]
        .units
        .push(make_unit(INST_P1_U0, UNIT_FIRE_MAGES, 3, UnitState::Ready, false));

    let mut undo = UndoStack::new();
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let play = LegalAction::PlayCardBasic {
        hand_index: 0,
        card_id: CardId::from(CARD_MAGIC_TALENT),
    };
    assert!(legal.actions.contains(&play));
    apply_legal_action(&mut state, &mut undo, 0, &play, legal.epoch).unwrap();

    // Discard side card (March) if prompted, then pick powered Energy Steal spell entry.
    if matches!(
        state.players[0].pending.active,
        Some(ActivePending::Choice(PendingChoice {
            resolution: ChoiceResolution::DiscardThenContinue { .. },
            ..
        }))
    ) {
        resolve_choice_action(&mut state, &mut undo, 0, 0);
    }

    // Choose powered Energy Steal from MagicTalentSpellSelect.
    let steal_idx = match &state.players[0].pending.active {
        Some(ActivePending::Choice(PendingChoice {
            resolution: ChoiceResolution::MagicTalentSpellSelect { spell_entries },
            ..
        })) => spell_entries
            .iter()
            .position(|e| {
                e.spell_id.as_str() == CARD_ENERGY_FLOW
                    && e.mode == mk_types::pending::EffectMode::Powered
            })
            .expect("expected powered Energy Flow option in Magic Talent"),
        _ => panic!("expected MagicTalentSpellSelect"),
    };
    resolve_choice_action(&mut state, &mut undo, 0, steal_idx);

    assert_eq!(state.players[0].units[0].state, UnitState::Ready);
    assert!(!state.players[0].units[0].wounded);
    assert_eq!(
        choice_options(&state, 0),
        vec!["Skip", &format!("Spend {UNIT_FIRE_MAGES} (Tovak)")]
    );
    resolve_choice_action(&mut state, &mut undo, 0, 1);
    assert_eq!(state.players[1].units[0].state, UnitState::Spent);
    assert!(state.players[0].pending.active.is_none());
}

#[test]
fn energy_flow_single_spent_unit_preserves_continuation_across_multiple_rivals() {
    let scenario = mk_data::scenarios::get_scenario(mk_data::scenarios::SCENARIO_FULL_CONQUEST_2P)
        .expect("scenario");
    let mut state = create_multiplayer_game(
        42,
        &[Hero::Arythea, Hero::Tovak, Hero::Goldyx],
        scenario,
        mk_data::scenarios::SCENARIO_FULL_CONQUEST_2P,
    );
    state.round_phase = RoundPhase::PlayerTurns;
    state.current_player_index = 0;
    state.turn_order = state.players.iter().map(|p| p.id.clone()).collect();
    state.players[0]
        .units
        .push(make_unit(INST_P0_U0, UNIT_PEASANTS, 1, UnitState::Spent, false));
    state.players[1]
        .units
        .push(make_unit(INST_P1_U0, UNIT_PEASANTS, 1, UnitState::Ready, false));
    state.players[2]
        .units
        .push(make_unit(INST_P2_U0, UNIT_UTEM_GUARDSMEN, 2, UnitState::Ready, false));

    // Run EnergyFlow (single spent caster unit → NeedsChoiceWith) followed by a source-attributed
    // GainMove(2) through the production continuation installer (`apply_legal_action` -> `continuation::run_effect`).
    state.players[0].pending.active = Some(ActivePending::Choice(PendingChoice {
        card_id: Some(CardId::from(CARD_ENERGY_FLOW)),
        skill_id: None,
        unit_instance_id: None,
        options: vec![CardEffect::EnergyFlow { heal: false }],
        continuation: vec![ContinuationEntry {
            effect: CardEffect::GainMove { amount: 2 },
            source_card_id: Some(CardId::from(CARD_ENERGY_FLOW)),
        }],
        movement_bonus_applied: false,
        resolution: ChoiceResolution::Standard,
    }));
    let mut undo = UndoStack::new();
    resolve_choice_action(&mut state, &mut undo, 0, 0);
    assert_eq!(state.players[0].units[0].state, UnitState::Ready);
    assert_eq!(state.players[0].move_points, 0);
    match &state.players[0].pending.active {
        Some(ActivePending::Choice(PendingChoice {
            card_id,
            continuation,
            resolution:
                ChoiceResolution::EnergyFlowSpendRivalUnit {
                    rival_player_id, ..
                },
            ..
        })) => {
            assert_eq!(card_id.as_ref().map(CardId::as_str), Some(CARD_ENERGY_FLOW));
            assert_eq!(rival_player_id, &state.players[1].id);
            assert_eq!(continuation.len(), 1);
            assert!(matches!(
                continuation[0].effect,
                CardEffect::GainMove { amount: 2 }
            ));
            assert_eq!(
                continuation[0].source_card_id,
                Some(CardId::from(CARD_ENERGY_FLOW))
            );
        }
        _ => panic!("expected NeedsChoice with EnergyFlowSpendRivalUnit and preserved continuation"),
    }
    // Intermediate rival choice (P1): move_points must remain 0 while P2 prompt is installed.
    resolve_choice_action(&mut state, &mut undo, 0, 1);
    assert_eq!(state.players[1].units[0].state, UnitState::Spent);
    assert_eq!(state.players[0].move_points, 0);
    assert!(matches!(
        state.players[0].pending.active,
        Some(ActivePending::Choice(PendingChoice {
            card_id: Some(ref cid),
            resolution: ChoiceResolution::EnergyFlowSpendRivalUnit {
                ref rival_player_id,
                ..
            },
            ref continuation,
            ..
        })) if cid.as_str() == CARD_ENERGY_FLOW
            && rival_player_id == &state.players[2].id
            && continuation.len() == 1
    ));

    // Final rival choice (P2): continuation executes exactly once.
    resolve_choice_action(&mut state, &mut undo, 0, 0);
    assert_eq!(state.players[2].units[0].state, UnitState::Ready);
    assert_eq!(state.players[0].move_points, 2);
    assert!(state.players[0].pending.active.is_none());
}

#[test]
fn energy_flow_powered_multi_unit_heals_selected_and_allows_level_3_only() {
    let mut state = create_two_player_game(42, Hero::Arythea, Hero::Tovak);
    state.round_phase = RoundPhase::PlayerTurns;
    state.current_player_index = 0;
    state.turn_order = vec![state.players[0].id.clone(), state.players[1].id.clone()];
    // Two spent caster units: index 0 healthy, index 1 wounded Level IV.
    state.players[0]
        .units
        .push(make_unit(INST_P0_U0, UNIT_PEASANTS, 1, UnitState::Spent, false));
    state.players[0].units.push(make_unit(
        INST_P0_L4,
        UNIT_ALTEM_GUARDIANS,
        4,
        UnitState::Spent,
        true,
    ));
    // Rival holds Ready Level II, Level III, and Level IV units.
    state.players[1].units.push(make_unit(
        INST_P1_L2,
        UNIT_UTEM_GUARDSMEN,
        2,
        UnitState::Ready,
        false,
    ));
    state.players[1].units.push(make_unit(
        INST_P1_L3,
        UNIT_FIRE_MAGES,
        3,
        UnitState::Ready,
        false,
    ));
    state.players[1].units.push(make_unit(
        INST_P1_L4,
        UNIT_ALTEM_MAGES,
        4,
        UnitState::Ready,
        false,
    ));

    let mut queue = EffectQueue::new();
    queue.push(
        CardEffect::EnergyFlow { heal: true },
        Some(CardId::from(CARD_ENERGY_FLOW)),
    );
    let drain = queue.drain(&mut state, 0);
    assert!(matches!(
        drain,
        DrainResult::NeedsChoice {
            resolution: ChoiceResolution::EnergyFlowTarget { heal: true, .. },
            ..
        }
    ));
    install_choice(&mut state, 0, Some(CardId::from(CARD_ENERGY_FLOW)), drain);

    let mut undo = UndoStack::new();
    // Pick the wounded Level IV unit (choice_index 1).
    resolve_choice_action(&mut state, &mut undo, 0, 1);
    assert_eq!(state.players[0].units[0].state, UnitState::Spent);
    assert_eq!(state.players[0].units[1].state, UnitState::Ready);
    assert!(!state.players[0].units[1].wounded);
    assert_eq!(
        state.players[0].units_healed_this_turn,
        vec![UnitInstanceId::from(INST_P0_L4)]
    );

    // Powered Energy Steal must allow Level II & III rivals and exclude Level IV.
    match &state.players[0].pending.active {
        Some(ActivePending::Choice(PendingChoice {
            resolution:
                ChoiceResolution::EnergyFlowSpendRivalUnit {
                    eligible_unit_indices,
                    max_level,
                    ..
                },
            ..
        })) => {
            assert_eq!(*max_level, 3);
            assert_eq!(*eligible_unit_indices, vec![0, 1]);
        }
        _ => panic!("expected EnergyFlowSpendRivalUnit with max_level 3"),
    }
    assert_eq!(
        choice_options(&state, 0),
        vec![
            "Skip".to_string(),
            format!("Spend {UNIT_UTEM_GUARDSMEN} (Tovak)"),
            format!("Spend {UNIT_FIRE_MAGES} (Tovak)"),
        ]
    );
}
