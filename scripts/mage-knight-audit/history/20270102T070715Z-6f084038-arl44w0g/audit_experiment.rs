use mk_data::cards::{
    CARD_CURE, CARD_ENERGY_FLOW, CARD_FORCE_OF_NATURE, CARD_MARCH, CARD_RUSH_OF_ADRENALINE,
    CARD_STAMINA, CARD_SWIFTNESS,
};
use mk_data::enemies::ENEMY_PROWLERS;
use mk_data::enemy_piles::format_enemy_token_id;
use mk_data::scenarios::{lost_relic_solo, SCENARIO_LOST_RELIC_SOLO};
use mk_data::tactics::TACTIC_EARLY_BIRD;
use mk_data::units::UNIT_PEASANTS;
use mk_engine::action_pipeline::apply_checked_action;
use mk_engine::combat::{execute_enter_combat, EnterCombatOptions};
use mk_engine::legal_actions::enumerate_legal_actions_with_undo;
use mk_engine::setup::{create_solo_game, create_solo_game_with_scenario, place_initial_tiles};
use mk_engine::undo::UndoStack;
use mk_types::enums::{
    BasicManaColor, CombatPhase, Hero, ManaColor, SidewaysAs, TimeOfDay, UnitState,
};
use mk_types::hex::HexCoord;
use mk_types::ids::{CardId, EnemyTokenId, TacticId, UnitId, UnitInstanceId};
use mk_types::legal_action::LegalAction;
use mk_types::state::{Crystals, GameState, ManaToken, ManaTokenSource, PlayerUnit};
use std::collections::{BTreeSet, VecDeque};

fn apply_ok(state: &mut GameState, undo: &mut UndoStack, action: &LegalAction) {
    let epoch = state.action_epoch;
    apply_checked_action(state, undo, 0, action, epoch)
        .unwrap_or_else(|err| panic!("checked action {action:?} failed: {err:?}"));
}

fn setup_solo_base(seed: u32) -> (GameState, UndoStack) {
    let mut state = create_solo_game(seed, Hero::Tovak);
    place_initial_tiles(&mut state);
    let mut undo = UndoStack::new();
    apply_ok(
        &mut state,
        &mut undo,
        &LegalAction::SelectTactic {
            tactic_id: TacticId::from(TACTIC_EARLY_BIRD),
        },
    );
    state.time_of_day = TimeOfDay::Night;
    state.players[0].crystals = Crystals {
        red: 1,
        blue: 1,
        green: 1,
        white: 1,
    };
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
    state.players[0].deck = vec![CardId::from(CARD_MARCH); 6];
    (state, undo)
}

fn enter_combat_prowlers(state: &mut GameState) {
    let tokens = vec![EnemyTokenId::from(format_enemy_token_id(ENEMY_PROWLERS, 1))];
    execute_enter_combat(state, 0, &tokens, false, None, EnterCombatOptions::default())
        .expect("enter combat");
    assert_eq!(state.combat.as_ref().unwrap().phase, CombatPhase::RangedSiege);
}

fn make_peasants(unit_state: UnitState, wounded: bool) -> PlayerUnit {
    PlayerUnit {
        instance_id: UnitInstanceId::from("unit_peasants_0"),
        unit_id: UnitId::from(UNIT_PEASANTS),
        level: 1,
        state: unit_state,
        wounded,
        poisoned: false,
        used_resistance_this_combat: false,
        used_ability_indices: Vec::new(),
        mana_token: None,
    }
}

fn bfs_dist_to_rampager(state: &GameState, start: HexCoord) -> i32 {
    let mut visited = BTreeSet::new();
    let mut q = VecDeque::new();
    visited.insert(start);
    q.push_back((start, 0i32));
    while let Some((cur, d)) = q.pop_front() {
        if cur.neighbors().iter().any(|nb| {
            state
                .map
                .hexes
                .get(&nb.key())
                .is_some_and(|h| !h.enemies.is_empty() && !h.rampaging_enemies.is_empty())
        }) {
            return d;
        }
        for nb in cur.neighbors() {
            if visited.contains(&nb) {
                continue;
            }
            if let Some(h) = state.map.hexes.get(&nb.key()) {
                if h.terrain != mk_types::enums::Terrain::Lake
                    && h.terrain != mk_types::enums::Terrain::Mountain
                {
                    visited.insert(nb);
                    q.push_back((nb, d + 1));
                }
            }
        }
    }
    999
}

/// Control 1 (Force of Nature justified pruning): outside combat (`CardCategory::Combat`),
/// with 0 units in combat, and in Attack phase (after damage assignment).
#[test]
fn control_1880_force_of_nature_pruned_outside_combat_without_units_and_in_attack() {
    let (mut state, mut undo) = setup_solo_base(801);
    state.players[0].hand = vec![CardId::from(CARD_FORCE_OF_NATURE), CardId::from(CARD_MARCH)];
    state.players[0].units.push(make_peasants(UnitState::Ready, false));

    let play_fon = LegalAction::PlayCardBasic {
        hand_index: 0,
        card_id: CardId::from(CARD_FORCE_OF_NATURE),
    };
    let outside = enumerate_legal_actions_with_undo(&state, 0, &undo).actions;
    assert!(!outside.contains(&play_fon), "Force of Nature Basic must not be playable outside combat");

    let mut no_units = state.clone();
    no_units.players[0].units.clear();
    enter_combat_prowlers(&mut no_units);
    let no_unit_acts = enumerate_legal_actions_with_undo(&no_units, 0, &UndoStack::new()).actions;
    assert!(!no_unit_acts.contains(&play_fon), "Force of Nature Basic must be pruned with 0 units");

    enter_combat_prowlers(&mut state);
    apply_ok(&mut state, &mut undo, &LegalAction::EndCombatPhase);
    apply_ok(&mut state, &mut undo, &LegalAction::EndCombatPhase);
    let ad = enumerate_legal_actions_with_undo(&state, 0, &undo).actions;
    if let Some(assign) = ad.iter().find(|a| matches!(a, LegalAction::AssignDamageToHero { .. })).cloned() {
        apply_ok(&mut state, &mut undo, &assign);
    }
    if state.combat.as_ref().unwrap().phase == CombatPhase::AssignDamage {
        apply_ok(&mut state, &mut undo, &LegalAction::EndCombatPhase);
    }
    assert_eq!(state.combat.as_ref().unwrap().phase, CombatPhase::Attack);
    let attack_acts = enumerate_legal_actions_with_undo(&state, 0, &undo).actions;
    assert!(!attack_acts.contains(&play_fon), "Force of Nature Basic must be pruned in Attack phase");
}

/// Control 2 (Rush of Adrenaline outside combat & Cure healing pruned in combat).
#[test]
fn control_1880_rush_outside_combat_and_healing_pruned_in_combat() {
    let (mut state, undo) = setup_solo_base(803);
    state.players[0].hand = vec![CardId::from(CARD_RUSH_OF_ADRENALINE), CardId::from(CARD_CURE)];
    let outside = enumerate_legal_actions_with_undo(&state, 0, &undo).actions;
    assert!(outside.contains(&LegalAction::PlayCardBasic {
        hand_index: 0,
        card_id: CardId::from(CARD_RUSH_OF_ADRENALINE),
    }));

    enter_combat_prowlers(&mut state);
    let in_combat = enumerate_legal_actions_with_undo(&state, 0, &undo).actions;
    assert!(
        !in_combat.contains(&LegalAction::PlayCardBasic {
            hand_index: 1,
            card_id: CardId::from(CARD_CURE),
        }),
        "Cure (healing) must remain pruned in combat"
    );
}

/// Control 3 (Energy Flow justified pruning): Energy Flow Basic pruned with 0 spent units;
/// Energy Steal (Powered, `heal: true`) pruned in all combat phases even with a spent wounded unit.
#[test]
fn control_1880_energy_flow_pruned_without_spent_unit_and_energy_steal_pruned_in_combat() {
    let (mut state, mut undo) = setup_solo_base(805);
    state.players[0].hand = vec![CardId::from(CARD_ENERGY_FLOW), CardId::from(CARD_MARCH)];
    state.players[0].units.push(make_peasants(UnitState::Ready, false));
    enter_combat_prowlers(&mut state);

    let play_basic = LegalAction::PlayCardBasic {
        hand_index: 0,
        card_id: CardId::from(CARD_ENERGY_FLOW),
    };
    let play_steal = LegalAction::PlayCardPowered {
        hand_index: 0,
        card_id: CardId::from(CARD_ENERGY_FLOW),
        mana_color: Some(BasicManaColor::Green),
    };
    let rs_ready = enumerate_legal_actions_with_undo(&state, 0, &undo).actions;
    assert!(!rs_ready.contains(&play_basic), "Energy Flow Basic must be pruned when no unit is spent");

    state.players[0].units[0].state = UnitState::Spent;
    state.players[0].units[0].wounded = true;
    let rs_spent = enumerate_legal_actions_with_undo(&state, 0, &undo).actions;
    assert!(!rs_spent.contains(&play_steal), "Energy Steal (healing) must stay pruned in RangedSiege");
    apply_ok(&mut state, &mut undo, &LegalAction::EndCombatPhase);
    let blk_spent = enumerate_legal_actions_with_undo(&state, 0, &undo).actions;
    assert!(!blk_spent.contains(&play_steal), "Energy Steal (healing) must stay pruned in Block");
}

/// Bug #1880a: Force of Nature Basic is useful and legal in RangedSiege and Block with an eligible unit.
#[test]
fn bug_1880_force_of_nature_basic_pruned_in_ranged_and_block() {
    let (mut state, mut undo) = setup_solo_base(802);
    state.players[0].hand = vec![CardId::from(CARD_FORCE_OF_NATURE), CardId::from(CARD_MARCH)];
    state.players[0].units.push(make_peasants(UnitState::Ready, false));
    enter_combat_prowlers(&mut state);

    let play_fon = LegalAction::PlayCardBasic {
        hand_index: 0,
        card_id: CardId::from(CARD_FORCE_OF_NATURE),
    };
    let rs_acts = enumerate_legal_actions_with_undo(&state, 0, &undo).actions;
    assert!(
        rs_acts.contains(&play_fon),
        "Force of Nature Basic must be legal in RangedSiege with an eligible unit; got {rs_acts:?}"
    );
    apply_ok(&mut state, &mut undo, &LegalAction::EndCombatPhase);
    let blk_acts = enumerate_legal_actions_with_undo(&state, 0, &undo).actions;
    assert!(
        blk_acts.contains(&play_fon),
        "Force of Nature Basic must be legal in Block with an eligible unit; got {blk_acts:?}"
    );
    apply_ok(&mut state, &mut undo, &play_fon);
    assert!(
        state.active_modifiers.iter().any(|m| matches!(
            m.effect,
            mk_types::modifier::ModifierEffect::GrantResistances { .. }
        )),
        "Force of Nature Basic must grant Physical resistance modifier to the unit"
    );
}

/// Bug #1880b: Rush of Adrenaline Basic and Powered pruned in RangedSiege, Block, and Attack.
#[test]
fn bug_1880_rush_of_adrenaline_pruned_in_combat_phases() {
    let (mut state, mut undo) = setup_solo_base(804);
    state.players[0].hand = vec![CardId::from(CARD_RUSH_OF_ADRENALINE), CardId::from(CARD_MARCH)];
    enter_combat_prowlers(&mut state);

    let play_basic = LegalAction::PlayCardBasic {
        hand_index: 0,
        card_id: CardId::from(CARD_RUSH_OF_ADRENALINE),
    };
    let play_pow_red = LegalAction::PlayCardPowered {
        hand_index: 0,
        card_id: CardId::from(CARD_RUSH_OF_ADRENALINE),
        mana_color: Some(BasicManaColor::Red),
    };
    let rs = enumerate_legal_actions_with_undo(&state, 0, &undo).actions;
    assert!(rs.contains(&play_basic) && rs.contains(&play_pow_red), "Rush of Adrenaline must be legal in RangedSiege");

    apply_ok(&mut state, &mut undo, &LegalAction::EndCombatPhase);
    let blk = enumerate_legal_actions_with_undo(&state, 0, &undo).actions;
    assert!(blk.contains(&play_basic) && blk.contains(&play_pow_red), "Rush of Adrenaline must be legal in Block");

    apply_ok(&mut state, &mut undo, &LegalAction::EndCombatPhase);
    if state.combat.as_ref().unwrap().phase == CombatPhase::AssignDamage {
        apply_ok(&mut state, &mut undo, &LegalAction::EndCombatPhase);
    }
    assert_eq!(state.combat.as_ref().unwrap().phase, CombatPhase::Attack);
    let atk = enumerate_legal_actions_with_undo(&state, 0, &undo).actions;
    assert!(atk.contains(&play_basic), "Rush of Adrenaline must be legal in Attack (e.g. for self-wounds)");
}

/// Bug #1880c: Energy Flow Basic (`heal: false`) pruned in RangedSiege, Block, and Attack despite a spent unit.
#[test]
fn bug_1880_energy_flow_basic_pruned_in_combat_with_spent_unit() {
    let (mut state, mut undo) = setup_solo_base(806);
    state.players[0].hand = vec![CardId::from(CARD_ENERGY_FLOW), CardId::from(CARD_MARCH)];
    state.players[0].units.push(make_peasants(UnitState::Spent, false));
    enter_combat_prowlers(&mut state);

    let play_basic = LegalAction::PlayCardBasic {
        hand_index: 0,
        card_id: CardId::from(CARD_ENERGY_FLOW),
    };
    let rs = enumerate_legal_actions_with_undo(&state, 0, &undo).actions;
    assert!(rs.contains(&play_basic), "Energy Flow Basic must be legal in RangedSiege with spent unit");

    apply_ok(&mut state, &mut undo, &LegalAction::EndCombatPhase);
    let blk = enumerate_legal_actions_with_undo(&state, 0, &undo).actions;
    assert!(blk.contains(&play_basic), "Energy Flow Basic must be legal in Block with spent unit");

    apply_ok(&mut state, &mut undo, &LegalAction::EndCombatPhase);
    if let Some(assign) = enumerate_legal_actions_with_undo(&state, 0, &undo)
        .actions
        .into_iter()
        .find(|a| matches!(a, LegalAction::AssignDamageToHero { .. }))
    {
        apply_ok(&mut state, &mut undo, &assign);
    }
    if state.combat.as_ref().unwrap().phase == CombatPhase::AssignDamage {
        apply_ok(&mut state, &mut undo, &LegalAction::EndCombatPhase);
    }
    assert_eq!(state.combat.as_ref().unwrap().phase, CombatPhase::Attack);
    let atk = enumerate_legal_actions_with_undo(&state, 0, &undo).actions;
    assert!(atk.contains(&play_basic), "Energy Flow Basic must be legal in Attack with spent unit");
    apply_ok(&mut state, &mut undo, &play_basic);
    if state.players[0].pending.has_active() {
        apply_ok(&mut state, &mut undo, &LegalAction::ResolveChoice { choice_index: 0 });
    }
    assert_eq!(state.players[0].units[0].state, UnitState::Ready, "Energy Flow Basic must ready the spent unit");
}

/// Zero-injection `from_setup` legal trace for #1880 (Lost Relic Solo seed 15):
/// Tovak legally drafts Rush of Adrenaline from the initial AA offer, draws it, moves to challenge
/// an initial rampaging enemy, and Rush of Adrenaline Basic is pruned in RangedSiege.
#[test]
fn bug_1880_from_setup_rush_of_adrenaline_pruned_in_combat() {
    let mut s = create_solo_game_with_scenario(15, Hero::Tovak, lost_relic_solo(), SCENARIO_LOST_RELIC_SOLO);
    place_initial_tiles(&mut s);
    let mut undo = UndoStack::new();
    let acts0 = enumerate_legal_actions_with_undo(&s, 0, &undo).actions;
    apply_ok(&mut s, &mut undo, &acts0[0]);
    let pick_rush = enumerate_legal_actions_with_undo(&s, 0, &undo)
        .actions
        .into_iter()
        .find(|a| matches!(a, LegalAction::ChooseLevelUpAdvancedAction { advanced_action_id } if advanced_action_id.as_str() == CARD_RUSH_OF_ADRENALINE))
        .expect("Rush of Adrenaline in initial AA offer for seed 15");
    apply_ok(&mut s, &mut undo, &pick_rush);
    apply_ok(&mut s, &mut undo, &LegalAction::SelectTactic { tactic_id: TacticId::from(TACTIC_EARLY_BIRD) });

    for _ in 0..80 {
        let has_rush = s.players[0].hand.iter().any(|c| c.as_str() == CARD_RUSH_OF_ADRENALINE);
        if s.combat.is_some() && has_rush {
            break;
        }
        let acts = enumerate_legal_actions_with_undo(&s, 0, &undo).actions;
        let pick = if has_rush {
            acts.iter()
                .find(|a| matches!(a, LegalAction::ChallengeRampaging { .. }))
                .or_else(|| acts.iter().find(|a| matches!(a, LegalAction::PlayCardBasic { card_id, .. } if matches!(card_id.as_str(), CARD_MARCH | CARD_STAMINA | CARD_SWIFTNESS))))
                .or_else(|| {
                    if s.players[0].move_points < 6 {
                        acts.iter().find(|a| match a {
                            LegalAction::PlayCardSideways { card_id, sideways_as: SidewaysAs::Move, .. } => card_id.as_str() != CARD_RUSH_OF_ADRENALINE,
                            _ => false,
                        })
                    } else {
                        None
                    }
                })
                .or_else(|| {
                    acts.iter()
                        .filter(|a| matches!(a, LegalAction::Move { .. }))
                        .min_by_key(|a| match a {
                            LegalAction::Move { target, cost } => (bfs_dist_to_rampager(&s, *target), *cost),
                            _ => (999, 999),
                        })
                })
                .or_else(|| acts.iter().find(|a| matches!(a, LegalAction::EndTurn)))
                .unwrap()
                .clone()
        } else {
            acts.iter()
                .find(|a| matches!(a, LegalAction::EndTurn | LegalAction::SelectTactic { .. }))
                .or_else(|| acts.iter().find(|a| matches!(a, LegalAction::PlayCardBasic { .. } | LegalAction::PlayCardSideways { .. })))
                .unwrap()
                .clone()
        };
        apply_ok(&mut s, &mut undo, &pick);
    }

    assert!(s.combat.is_some(), "entered combat legally from setup");
    let rush_idx = s.players[0]
        .hand
        .iter()
        .position(|c| c.as_str() == CARD_RUSH_OF_ADRENALINE)
        .expect("Rush of Adrenaline in hand");
    let legal = enumerate_legal_actions_with_undo(&s, 0, &undo).actions;
    assert!(
        legal.contains(&LegalAction::PlayCardBasic {
            hand_index: rush_idx,
            card_id: CardId::from(CARD_RUSH_OF_ADRENALINE),
        }),
        "from_setup seed 15: legally acquired Rush of Adrenaline must be legal in RangedSiege; got {legal:?}"
    );
}
