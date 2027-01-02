//! Regression and behavioral tests for Issue #1926:
//! Magic Familiars (`UNIT_MAGIC_FAMILIARS`) recruit basic-mana payment,
//! `PlayerUnit.mana_token` placement, Round-start `UnitMaintenance` trigger,
//! colored ability bonuses (without consuming the token), Bonds/Banner/Invocation/
//! Mana Enhancement/combat_search parity, Undo, and `HigherLevelDraft`.

use std::collections::{BTreeSet, VecDeque};

use mk_data::cards::{
    CARD_BANNER_OF_COMMAND, CARD_MARCH, CARD_NOROWAS_NOBLE_MANNERS, CARD_STAMINA, CARD_SWIFTNESS,
    CARD_WOUND,
};
use mk_data::enemies::ENEMY_DIGGERS;
use mk_data::scenarios::{apply_higher_level_variant, solo_conquest, SCENARIO_SOLO_CONQUEST};
use mk_data::skills::{
    SKILL_ARYTHEA_INVOCATION, SKILL_KRANG_MANA_ENHANCEMENT, SKILL_NOROWAS_BONDS_OF_LOYALTY,
};
use mk_data::tactics::{TACTIC_EARLY_BIRD, TACTIC_GREAT_START};
use mk_data::units::{
    get_unit, UNIT_MAGIC_FAMILIARS, UNIT_NORTHERN_MONKS, UNIT_PEASANTS,
};
use mk_engine::action_pipeline::{apply_checked_action, apply_legal_action};
use mk_engine::client_state::to_client_state;
use mk_engine::combat_search::{search_combat, CombatSearchConfig};
use mk_engine::legal_actions::{enumerate_legal_actions, enumerate_legal_actions_with_undo};
use mk_engine::setup::{
    create_solo_game, create_solo_game_with_scenario, place_initial_tiles,
};
use mk_engine::undo::UndoStack;
use mk_types::enums::{
    BasicManaColor, CombatPhase, Hero, ManaColor, RoundPhase, SidewaysAs, SiteType, TimeOfDay,
    UnitState,
};
use mk_types::events::GameEvent;
use mk_types::hex::HexCoord;
use mk_types::ids::{CardId, CombatInstanceId, EnemyId, SkillId, TacticId, UnitId, UnitInstanceId};
use mk_types::legal_action::{HigherLevelDraftAction, LegalAction};
use mk_types::pending::{ActivePending, LevelUpRewardPhase};
use mk_types::state::{
    CombatEnemy, CombatEnemyOrigin, CombatState, Crystals, GameState, ManaToken, ManaTokenSource,
    PlayerFlags, PlayerUnit, Site,
};

const TEST_ENEMY_INSTANCE_ID: &str = "enemy_mf_0";
const TEST_WOUNDED_UNIT_INSTANCE_ID: &str = "unit_wounded_control";

fn apply_ok(
    state: &mut GameState,
    undo: &mut UndoStack,
    player_idx: usize,
    action: &LegalAction,
) -> Vec<GameEvent> {
    let epoch = state.action_epoch;
    match apply_checked_action(state, undo, player_idx, action, epoch) {
        Ok(result) => result.events,
        Err(err) => {
            let legal = enumerate_legal_actions_with_undo(state, player_idx, undo).actions;
            panic!(
                "expected legal action {action:?} to succeed, got {err:?}\n  pending={:?}\n  legal={:?}",
                state.players[player_idx].pending.active, legal,
            );
        }
    }
}

fn finish_tactics_solo(state: &mut GameState, undo: &mut UndoStack, tactic_id: &str) {
    apply_ok(
        state,
        undo,
        0,
        &LegalAction::SelectTactic {
            tactic_id: TacticId::from(tactic_id),
        },
    );
    assert_eq!(state.round_phase, RoundPhase::PlayerTurns);
}

fn place_site_at_player(
    state: &mut GameState,
    player_idx: usize,
    site_type: SiteType,
    conquered: bool,
) -> HexCoord {
    let pos = state.players[player_idx].position.expect("player position");
    let hex = state.map.hexes.get_mut(&pos.key()).expect("player hex");
    hex.enemies.clear();
    hex.site = Some(Site {
        site_type,
        owner: conquered.then(|| state.players[player_idx].id.clone()),
        is_conquered: conquered,
        is_burned: false,
        is_secret: false,
        city_color: None,
        mine_color: None,
        deep_mine_colors: None,
    });
    pos
}

fn clear_all_player_mana(state: &mut GameState, player_idx: usize) {
    state.players[player_idx].pure_mana.clear();
    state.players[player_idx].crystals = Crystals::default();
    state.source.dice.clear();
}

fn push_effect_token(state: &mut GameState, player_idx: usize, color: ManaColor) {
    state.players[player_idx].pure_mana.push(ManaToken {
        color,
        source: ManaTokenSource::Effect,
        cannot_power_spells: false,
    });
}

fn recruit_magic_familiars_with_color(
    state: &mut GameState,
    undo: &mut UndoStack,
    color: BasicManaColor,
) -> UnitInstanceId {
    let recruit = enumerate_legal_actions_with_undo(state, 0, undo)
        .actions
        .into_iter()
        .find(|a| {
            matches!(
                a,
                LegalAction::RecruitUnit {
                    unit_id,
                    mana_color: Some(c),
                    use_bonds_of_loyalty: false,
                    ..
                } if unit_id.as_str() == UNIT_MAGIC_FAMILIARS && *c == color
            )
        })
        .unwrap_or_else(|| {
            panic!("expected RecruitUnit(Magic Familiars, {color:?}) to be enumerated")
        });
    apply_ok(state, undo, 0, &recruit);
    state.players[0]
        .units
        .last()
        .expect("recruited Magic Familiars")
        .instance_id
        .clone()
}

fn setup_recruited_magic_familiars(color: BasicManaColor) -> (GameState, UndoStack, UnitInstanceId) {
    let mut state = create_solo_game(42, Hero::Norowas);
    place_initial_tiles(&mut state);
    let mut undo = UndoStack::new();
    finish_tactics_solo(&mut state, &mut undo, TACTIC_EARLY_BIRD);

    place_site_at_player(&mut state, 0, SiteType::MagicalGlade, false);
    state.offers.units = vec![UnitId::from(UNIT_MAGIC_FAMILIARS)];
    clear_all_player_mana(&mut state, 0);
    push_effect_token(&mut state, 0, ManaColor::from(color));
    state.players[0].influence_points = get_unit(UNIT_MAGIC_FAMILIARS).unwrap().influence_cost;

    apply_ok(&mut state, &mut undo, 0, &LegalAction::BeginInteraction);
    let unit_inst = recruit_magic_familiars_with_color(&mut state, &mut undo, color);
    assert_eq!(
        state.players[0].units[0].mana_token.as_ref().map(|t| t.color),
        Some(ManaColor::from(color))
    );
    (state, undo, unit_inst)
}

fn setup_simple_combat_at_phase(state: &mut GameState, phase: CombatPhase, enemy_id: &str) {
    state.combat = Some(Box::new(CombatState {
        phase,
        enemies: vec![CombatEnemy {
            instance_id: CombatInstanceId::from(TEST_ENEMY_INSTANCE_ID),
            enemy_id: EnemyId::from(enemy_id),
            is_blocked: false,
            is_defeated: false,
            damage_assigned: false,
            is_required_for_conquest: false,
            summoned_by_instance_id: None,
            is_summoner_hidden: false,
            attacks_blocked: vec![false],
            attacks_damage_assigned: vec![false],
            attacks_cancelled: vec![false],
            origin: CombatEnemyOrigin::EncounterOnly { token_id: None },
        }],
        ..CombatState::default()
    }));
}

fn advance_to_round_2(state: &mut GameState, undo: &mut UndoStack) {
    apply_ok(state, undo, 0, &LegalAction::EndTurn);
    for _ in 0..12 {
        if state.round == 2 {
            break;
        }
        let actions = enumerate_legal_actions_with_undo(state, 0, undo).actions;
        if actions.contains(&LegalAction::AnnounceEndOfRound) {
            apply_ok(state, undo, 0, &LegalAction::AnnounceEndOfRound);
        } else if let Some(sw) = actions.iter().find(|a| {
            matches!(
                a,
                LegalAction::PlayCardSideways {
                    sideways_as: SidewaysAs::Move,
                    ..
                }
            )
        }) {
            let sw = sw.clone();
            apply_ok(state, undo, 0, &sw);
            apply_ok(state, undo, 0, &LegalAction::EndTurn);
        } else if actions.contains(&LegalAction::ForfeitTurn) {
            apply_ok(state, undo, 0, &LegalAction::ForfeitTurn);
        } else {
            panic!("stuck advancing Round 1 -> Round 2: legal={actions:?}");
        }
    }
    assert_eq!(state.round, 2, "must have transitioned into Round 2");
}

/// Pure `from_setup` reachability setup (zero state injection): Norowas reaches a
/// MagicalGlade or Monastery on Turn 1, spends the turn's only Source die powering
/// Noble Manners + 2 sideways cards for 6 Influence, leaving 0 tokens, 0 crystals,
/// and `USED_MANA_FROM_SOURCE` set.
fn setup_from_setup_magic_familiars_zero_mana() -> (GameState, UndoStack, usize) {
    for seed in 1..5000u32 {
        let mut state = create_solo_game(seed, Hero::Norowas);
        place_initial_tiles(&mut state);

        let Some(offer_idx) = state
            .offers
            .units
            .iter()
            .position(|u| u.as_str() == UNIT_MAGIC_FAMILIARS)
        else {
            continue;
        };

        let has_white_or_gold = state.source.dice.iter().any(|d| {
            !d.is_depleted
                && d.taken_by_player_id.is_none()
                && matches!(d.color, ManaColor::White | ManaColor::Gold)
        });
        if !has_white_or_gold {
            continue;
        }

        let has_nearby_site = state.map.hexes.values().any(|h| {
            h.coord.distance(HexCoord::new(0, 0)) <= 3
                && h.site.as_ref().is_some_and(|s| {
                    matches!(s.site_type, SiteType::MagicalGlade | SiteType::Monastery)
                        && !s.is_burned
                })
        });
        if !has_nearby_site {
            continue;
        }

        let mut undo = UndoStack::new();
        finish_tactics_solo(&mut state, &mut undo, TACTIC_GREAT_START);

        if !state.players[0]
            .hand
            .iter()
            .any(|c| c.as_str() == CARD_NOROWAS_NOBLE_MANNERS)
        {
            continue;
        }

        for move_card in [CARD_MARCH, CARD_STAMINA, CARD_SWIFTNESS] {
            while state.players[0].hand.len() > 3 {
                let Some(idx) = state.players[0]
                    .hand
                    .iter()
                    .position(|c| c.as_str() == move_card)
                else {
                    break;
                };
                let act = LegalAction::PlayCardBasic {
                    hand_index: idx,
                    card_id: CardId::from(move_card),
                };
                if enumerate_legal_actions_with_undo(&state, 0, &undo)
                    .actions
                    .contains(&act)
                {
                    apply_ok(&mut state, &mut undo, 0, &act);
                } else {
                    break;
                }
            }
        }
        while state.players[0].hand.len() > 3 {
            let next_sideways = state.players[0].hand.iter().enumerate().find_map(|(i, c)| {
                (c.as_str() != CARD_NOROWAS_NOBLE_MANNERS).then_some((i, c.clone()))
            });
            let Some((idx, cid)) = next_sideways else {
                break;
            };
            let act = LegalAction::PlayCardSideways {
                hand_index: idx,
                card_id: cid,
                sideways_as: SidewaysAs::Move,
            };
            if enumerate_legal_actions_with_undo(&state, 0, &undo)
                .actions
                .contains(&act)
            {
                apply_ok(&mut state, &mut undo, 0, &act);
            } else {
                break;
            }
        }

        let mut queue = VecDeque::new();
        let mut visited = BTreeSet::new();
        let start_pos = state.players[0].position.unwrap();
        visited.insert((start_pos.q, start_pos.r));
        queue.push_back((state.clone(), undo.clone()));

        let mut reached = None;
        while let Some((cur_s, cur_u)) = queue.pop_front() {
            let pos = cur_s.players[0].position.unwrap();
            if cur_s
                .map
                .hexes
                .get(&pos.key())
                .and_then(|h| h.site.as_ref())
                .is_some_and(|site| {
                    matches!(site.site_type, SiteType::MagicalGlade | SiteType::Monastery)
                        && !site.is_burned
                })
            {
                reached = Some((cur_s, cur_u));
                break;
            }
            for act in enumerate_legal_actions_with_undo(&cur_s, 0, &cur_u).actions {
                if let LegalAction::Move { target, .. } = act {
                    if visited.insert((target.q, target.r)) {
                        let mut ns = cur_s.clone();
                        let mut nu = cur_u.clone();
                        apply_ok(&mut ns, &mut nu, 0, &act);
                        queue.push_back((ns, nu));
                    }
                }
            }
        }

        let Some((mut state, mut undo)) = reached else {
            continue;
        };

        if !enumerate_legal_actions_with_undo(&state, 0, &undo)
            .actions
            .contains(&LegalAction::BeginInteraction)
        {
            continue;
        }
        apply_ok(&mut state, &mut undo, 0, &LegalAction::BeginInteraction);

        let nm_powered = enumerate_legal_actions_with_undo(&state, 0, &undo)
            .actions
            .into_iter()
            .find(|a| {
                matches!(
                    a,
                    LegalAction::PlayCardPowered {
                        card_id,
                        mana_color: Some(BasicManaColor::White),
                        ..
                    } if card_id.as_str() == CARD_NOROWAS_NOBLE_MANNERS
                )
            });
        let Some(nm_act) = nm_powered else {
            continue;
        };
        apply_ok(&mut state, &mut undo, 0, &nm_act);
        if matches!(state.players[0].pending.active, Some(ActivePending::Choice(_))) {
            apply_ok(
                &mut state,
                &mut undo,
                0,
                &LegalAction::ResolveChoice { choice_index: 0 },
            );
        }

        for _ in 0..2 {
            if state.players[0].influence_points >= 6 {
                break;
            }
            let Some(sw_inf) = enumerate_legal_actions_with_undo(&state, 0, &undo)
                .actions
                .into_iter()
                .find(|a| {
                    matches!(
                        a,
                        LegalAction::PlayCardSideways {
                            sideways_as: SidewaysAs::Influence,
                            ..
                        }
                    )
                })
            else {
                break;
            };
            apply_ok(&mut state, &mut undo, 0, &sw_inf);
        }

        if state.players[0].influence_points < 6 {
            continue;
        }

        assert!(state.players[0].pure_mana.is_empty());
        assert_eq!(state.players[0].crystals, Crystals::default());
        assert!(state.players[0]
            .flags
            .contains(PlayerFlags::USED_MANA_FROM_SOURCE));

        return (state, undo, offer_idx);
    }
    panic!("failed to find a from_setup seed for Magic Familiars at Glade/Monastery");
}

// =============================================================================
// 1. Recruitment mana gating, controls, Gold-during-Day, & direct validation
// =============================================================================

#[test]
fn magic_familiars_cannot_recruit_with_zero_mana_from_setup() {
    let (state, undo, offer_idx) = setup_from_setup_magic_familiars_zero_mana();

    let recruit_action = enumerate_legal_actions_with_undo(&state, 0, &undo)
        .actions
        .into_iter()
        .find(|a| {
            matches!(
                a,
                LegalAction::RecruitUnit { unit_id, offer_index, .. }
                if unit_id.as_str() == UNIT_MAGIC_FAMILIARS && *offer_index == offer_idx
            )
        });

    assert!(
        recruit_action.is_none(),
        "Magic Familiars must NOT be recruitable with 0 tokens, 0 crystals, and USED_MANA_FROM_SOURCE set, yet engine offered {recruit_action:?}"
    );
}

#[test]
fn control_regular_unit_without_mana_cost_recruits_with_zero_mana() {
    let mut state = create_solo_game(42, Hero::Norowas);
    place_initial_tiles(&mut state);
    let mut undo = UndoStack::new();
    finish_tactics_solo(&mut state, &mut undo, TACTIC_EARLY_BIRD);

    place_site_at_player(&mut state, 0, SiteType::Monastery, false);
    state.offers.units = vec![UnitId::from(UNIT_NORTHERN_MONKS)];
    state.players[0].influence_points = get_unit(UNIT_NORTHERN_MONKS).unwrap().influence_cost;
    clear_all_player_mana(&mut state, 0);
    state.players[0]
        .flags
        .insert(PlayerFlags::USED_MANA_FROM_SOURCE);

    apply_ok(&mut state, &mut undo, 0, &LegalAction::BeginInteraction);
    let recruit_action = enumerate_legal_actions_with_undo(&state, 0, &undo)
        .actions
        .into_iter()
        .find(|a| {
            matches!(
                a,
                LegalAction::RecruitUnit {
                    unit_id,
                    mana_color: None,
                    ..
                } if unit_id.as_str() == UNIT_NORTHERN_MONKS
            )
        })
        .expect("Northern Monks (0 mana cost) should be recruitable with 0 mana");

    apply_ok(&mut state, &mut undo, 0, &recruit_action);
    assert_eq!(state.players[0].units.len(), 1);
    assert_eq!(state.players[0].units[0].unit_id.as_str(), UNIT_NORTHERN_MONKS);
    assert_eq!(state.players[0].units[0].mana_token, None);
    let client = to_client_state(&state, &state.players[0].id);
    assert_eq!(client.players[0].units[0].mana_token, None);
}

#[test]
fn direct_recruit_rejects_missing_or_unaffordable_mana_without_mutating_state() {
    let mut state = create_solo_game(42, Hero::Norowas);
    place_initial_tiles(&mut state);
    let mut undo = UndoStack::new();
    finish_tactics_solo(&mut state, &mut undo, TACTIC_EARLY_BIRD);

    place_site_at_player(&mut state, 0, SiteType::Monastery, false);
    state.offers.units = vec![
        UnitId::from(UNIT_MAGIC_FAMILIARS),
        UnitId::from(UNIT_NORTHERN_MONKS),
    ];
    clear_all_player_mana(&mut state, 0);
    state.players[0].influence_points = 7;
    apply_ok(&mut state, &mut undo, 0, &LegalAction::BeginInteraction);

    let snapshot = state.clone();
    let undo_depth = undo.depth();
    let epoch = state.action_epoch;

    // 1. Magic Familiars with mana_color: None must be rejected atomically.
    let err = apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::RecruitUnit {
            unit_id: UnitId::from(UNIT_MAGIC_FAMILIARS),
            offer_index: 0,
            influence_cost: 6,
            use_bonds_of_loyalty: false,
            discount_reputation_penalty: 0,
            mana_color: None,
        },
        epoch,
    );
    assert!(err.is_err());
    assert_eq!(state.players[0].influence_points, snapshot.players[0].influence_points);
    assert_eq!(state.players[0].units.len(), 0);
    assert_eq!(state.offers.units.len(), 2);
    assert_eq!(undo.depth(), undo_depth);

    // 2. Magic Familiars with unaffordable mana color must be rejected atomically.
    let err = apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::RecruitUnit {
            unit_id: UnitId::from(UNIT_MAGIC_FAMILIARS),
            offer_index: 0,
            influence_cost: 6,
            use_bonds_of_loyalty: false,
            discount_reputation_penalty: 0,
            mana_color: Some(BasicManaColor::Blue),
        },
        epoch,
    );
    assert!(err.is_err());
    assert_eq!(state.players[0].influence_points, snapshot.players[0].influence_points);
    assert_eq!(state.players[0].units.len(), 0);
    assert_eq!(undo.depth(), undo_depth);

    // 3. Regular unit must reject a spurious mana_color payment.
    push_effect_token(&mut state, 0, ManaColor::Red);
    let err = apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::RecruitUnit {
            unit_id: UnitId::from(UNIT_NORTHERN_MONKS),
            offer_index: 1,
            influence_cost: 7,
            use_bonds_of_loyalty: false,
            discount_reputation_penalty: 0,
            mana_color: Some(BasicManaColor::Red),
        },
        epoch,
    );
    assert!(err.is_err());
    assert_eq!(state.players[0].units.len(), 0);
    assert_eq!(state.players[0].pure_mana.len(), 1);
}

#[test]
fn day_gold_offers_all_four_basic_colors_and_night_gold_or_black_cannot_recruit() {
    let mut state = create_solo_game(42, Hero::Norowas);
    place_initial_tiles(&mut state);
    let mut undo = UndoStack::new();
    finish_tactics_solo(&mut state, &mut undo, TACTIC_EARLY_BIRD);

    place_site_at_player(&mut state, 0, SiteType::MagicalGlade, false);
    state.offers.units = vec![UnitId::from(UNIT_MAGIC_FAMILIARS)];
    state.players[0].influence_points = 6;
    clear_all_player_mana(&mut state, 0);
    push_effect_token(&mut state, 0, ManaColor::Gold);
    apply_ok(&mut state, &mut undo, 0, &LegalAction::BeginInteraction);

    // Night + Gold (no AllowGoldAtNight) cannot recruit Magic Familiars.
    state.time_of_day = TimeOfDay::Night;
    let night_gold_recruits: Vec<_> = enumerate_legal_actions_with_undo(&state, 0, &undo)
        .actions
        .into_iter()
        .filter(|a| matches!(a, LegalAction::RecruitUnit { .. }))
        .collect();
    assert!(
        night_gold_recruits.is_empty(),
        "Gold mana at Night must not recruit Magic Familiars"
    );

    // Night + Black (no BlackAsAnyColor) cannot recruit Magic Familiars.
    state.players[0].pure_mana.clear();
    push_effect_token(&mut state, 0, ManaColor::Black);
    let night_black_recruits: Vec<_> = enumerate_legal_actions_with_undo(&state, 0, &undo)
        .actions
        .into_iter()
        .filter(|a| matches!(a, LegalAction::RecruitUnit { .. }))
        .collect();
    assert!(
        night_black_recruits.is_empty(),
        "Black mana at Night must not recruit Magic Familiars"
    );

    // Day + Gold offers all 4 basic colors and places the chosen basic color (never Gold).
    state.time_of_day = TimeOfDay::Day;
    state.players[0].pure_mana.clear();
    push_effect_token(&mut state, 0, ManaColor::Gold);
    let offered_colors: Vec<BasicManaColor> = enumerate_legal_actions_with_undo(&state, 0, &undo)
        .actions
        .into_iter()
        .filter_map(|a| match a {
            LegalAction::RecruitUnit {
                unit_id,
                mana_color: Some(c),
                ..
            } if unit_id.as_str() == UNIT_MAGIC_FAMILIARS => Some(c),
            _ => None,
        })
        .collect();
    assert_eq!(
        offered_colors,
        vec![
            BasicManaColor::Red,
            BasicManaColor::Blue,
            BasicManaColor::Green,
            BasicManaColor::White,
        ]
    );

    recruit_magic_familiars_with_color(&mut state, &mut undo, BasicManaColor::Blue);
    assert!(state.players[0].pure_mana.is_empty(), "Gold token must be consumed");
    assert_eq!(
        state.players[0].units[0].mana_token.as_ref().map(|t| t.color),
        Some(ManaColor::Blue),
        "Gold during Day must place the chosen basic color token (Blue), not Gold"
    );
}

#[test]
fn recruit_consumes_source_die_and_crystal_and_undo_restores_all_state() {
    // Part A: Source die payment + Undo
    let mut state = create_solo_game(42, Hero::Norowas);
    place_initial_tiles(&mut state);
    let mut undo = UndoStack::new();
    finish_tactics_solo(&mut state, &mut undo, TACTIC_EARLY_BIRD);

    place_site_at_player(&mut state, 0, SiteType::MagicalGlade, false);
    state.offers.units = vec![UnitId::from(UNIT_MAGIC_FAMILIARS)];
    state.players[0].influence_points = 6;
    state.players[0].pure_mana.clear();
    state.players[0].crystals = Crystals::default();
    state.source.dice.truncate(1);
    state.source.dice[0].color = ManaColor::Green;
    state.source.dice[0].is_depleted = false;
    state.source.dice[0].taken_by_player_id = None;

    apply_ok(&mut state, &mut undo, 0, &LegalAction::BeginInteraction);
    let die_id = state.source.dice[0].id.clone();

    recruit_magic_familiars_with_color(&mut state, &mut undo, BasicManaColor::Green);
    assert_eq!(state.players[0].units.len(), 1);
    assert_eq!(
        state.players[0].units[0].mana_token.as_ref().map(|t| t.color),
        Some(ManaColor::Green)
    );
    assert!(state.players[0]
        .flags
        .contains(PlayerFlags::USED_MANA_FROM_SOURCE));
    assert_eq!(state.players[0].used_die_ids, vec![die_id.clone()]);
    assert_eq!(
        state.source.dice[0].taken_by_player_id.as_ref(),
        Some(&state.players[0].id)
    );

    // Undo restores Source die, flag, Influence, offer, and removes the unit.
    apply_ok(&mut state, &mut undo, 0, &LegalAction::Undo);
    assert!(state.players[0].units.is_empty());
    assert_eq!(state.players[0].influence_points, 6);
    assert_eq!(state.offers.units, vec![UnitId::from(UNIT_MAGIC_FAMILIARS)]);
    assert!(!state.players[0]
        .flags
        .contains(PlayerFlags::USED_MANA_FROM_SOURCE));
    assert!(state.players[0].used_die_ids.is_empty());
    assert_eq!(state.source.dice[0].taken_by_player_id, None);

    // Part B: Crystal payment tracks spent_crystals_this_turn + Undo restores crystal.
    state.source.dice.clear();
    state.players[0].crystals.white = 1;
    recruit_magic_familiars_with_color(&mut state, &mut undo, BasicManaColor::White);
    assert_eq!(state.players[0].crystals.white, 0);
    assert_eq!(state.players[0].spent_crystals_this_turn.white, 1);
    assert_eq!(
        state.players[0].units[0].mana_token.as_ref().map(|t| t.color),
        Some(ManaColor::White)
    );

    apply_ok(&mut state, &mut undo, 0, &LegalAction::Undo);
    assert_eq!(state.players[0].crystals.white, 1);
    assert_eq!(state.players[0].spent_crystals_this_turn.white, 0);
    assert!(state.players[0].units.is_empty());
}

// =============================================================================
// 2. Round-start UnitMaintenance lifecycle & dynamic bonus update
// =============================================================================

#[test]
fn recruited_magic_familiars_triggers_round_2_maintenance_and_updates_active_bonus() {
    let mut state = create_solo_game(42, Hero::Norowas);
    place_initial_tiles(&mut state);
    let mut undo = UndoStack::new();
    finish_tactics_solo(&mut state, &mut undo, TACTIC_EARLY_BIRD);

    place_site_at_player(&mut state, 0, SiteType::MagicalGlade, false);
    state.offers.units = vec![UnitId::from(UNIT_MAGIC_FAMILIARS)];
    clear_all_player_mana(&mut state, 0);
    push_effect_token(&mut state, 0, ManaColor::Red);
    state.players[0].crystals.red = 1;
    state.players[0].influence_points = 6;

    apply_ok(&mut state, &mut undo, 0, &LegalAction::BeginInteraction);
    let first_card = state.players[0].hand[0].clone();
    apply_ok(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardSideways {
            hand_index: 0,
            card_id: first_card,
            sideways_as: SidewaysAs::Influence,
        },
    );
    let unit_inst = recruit_magic_familiars_with_color(&mut state, &mut undo, BasicManaColor::Red);
    assert_eq!(
        state.players[0].units[0].mana_token.as_ref().map(|t| t.color),
        Some(ManaColor::Red)
    );

    // Advance cleanly through Round 1 into Round 2.
    advance_to_round_2(&mut state, &mut undo);
    assert!(
        matches!(
            state.players[0].pending.active,
            Some(ActivePending::UnitMaintenance(_))
        ),
        "Legally recruited Magic Familiars must trigger Round 2 UnitMaintenance"
    );

    // Pick a Round 2 tactic, then resolve UnitMaintenance switching Red -> White.
    let tactic = enumerate_legal_actions_with_undo(&state, 0, &undo)
        .actions
        .into_iter()
        .find(|a| matches!(a, LegalAction::SelectTactic { .. }))
        .expect("Round 2 tactic");
    apply_ok(&mut state, &mut undo, 0, &tactic);
    assert_eq!(state.round_phase, RoundPhase::PlayerTurns);

    // Test disband branch on a clone first.
    let mut disband_state = state.clone();
    let mut disband_undo = undo.clone();
    apply_ok(
        &mut disband_state,
        &mut disband_undo,
        0,
        &LegalAction::ResolveUnitMaintenance {
            unit_instance_id: unit_inst.clone(),
            keep_unit: false,
            crystal_color: None,
            new_mana_token_color: None,
        },
    );
    assert!(
        disband_state.players[0].units.is_empty(),
        "Declining maintenance must disband Magic Familiars"
    );

    // Pay 1 Red crystal and place White token on the live state.
    apply_ok(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ResolveUnitMaintenance {
            unit_instance_id: unit_inst.clone(),
            keep_unit: true,
            crystal_color: Some(BasicManaColor::Red),
            new_mana_token_color: Some(BasicManaColor::White),
        },
    );
    assert_eq!(state.players[0].crystals.red, 0);
    assert_eq!(
        state.players[0].units[0].mana_token.as_ref().map(|t| t.color),
        Some(ManaColor::White)
    );

    // Resolve any stashed turn-start tactic decision if the picked tactic created one.
    if let Some(ActivePending::TacticDecision(_)) = &state.players[0].pending.active {
        let resolve = enumerate_legal_actions_with_undo(&state, 0, &undo)
            .actions
            .into_iter()
            .find(|a| matches!(a, LegalAction::ResolveTacticDecision { .. }))
            .unwrap();
        apply_ok(&mut state, &mut undo, 0, &resolve);
    }

    // With White token now active, Move gives 5 (3 + 2), NOT 3.
    let move_before = state.players[0].move_points;
    apply_ok(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ActivateUnit {
            unit_instance_id: unit_inst.clone(),
            ability_index: 2,
        },
    );
    apply_ok(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ResolveChoice { choice_index: 0 },
    );
    assert_eq!(state.players[0].move_points - move_before, 5);
    assert_eq!(
        state.players[0].units[0].mana_token.as_ref().map(|t| t.color),
        Some(ManaColor::White),
        "Activating Move must NOT consume Magic Familiars' mana_token"
    );
}

// =============================================================================
// 3. All 4 colored ability bonuses + matched non-matching controls + non-consumption
// =============================================================================

#[test]
fn magic_familiars_red_attack_bonus_vs_non_matching_control() {
    // Red token: Attack 3 + 2 = 5, token preserved, event description reflects Attack 5.
    let (mut state, mut undo, unit_inst) = setup_recruited_magic_familiars(BasicManaColor::Red);
    setup_simple_combat_at_phase(&mut state, CombatPhase::Attack, ENEMY_DIGGERS);

    let events = apply_ok(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ActivateUnit {
            unit_instance_id: unit_inst,
            ability_index: 0,
        },
    );
    assert_eq!(state.players[0].combat_accumulator.attack.normal, 5);
    assert_eq!(
        state.players[0].units[0].mana_token.as_ref().map(|t| t.color),
        Some(ManaColor::Red),
        "mana_token must NOT be consumed on activation"
    );
    assert!(events.iter().any(|e| matches!(
        e,
        GameEvent::UnitActivated {
            effect_description: Some(desc),
            ..
        } if desc == "Attack 5 Physical"
    )));

    // Control: Blue token gives base Attack 3.
    let (mut ctrl_state, mut ctrl_undo, ctrl_inst) =
        setup_recruited_magic_familiars(BasicManaColor::Blue);
    setup_simple_combat_at_phase(&mut ctrl_state, CombatPhase::Attack, ENEMY_DIGGERS);

    apply_ok(
        &mut ctrl_state,
        &mut ctrl_undo,
        0,
        &LegalAction::ActivateUnit {
            unit_instance_id: ctrl_inst,
            ability_index: 0,
        },
    );
    assert_eq!(ctrl_state.players[0].combat_accumulator.attack.normal, 3);
    assert_eq!(
        ctrl_state.players[0].units[0].mana_token.as_ref().map(|t| t.color),
        Some(ManaColor::Blue)
    );
}

#[test]
fn magic_familiars_blue_block_bonus_vs_non_matching_control() {
    // Blue token: Block 4 + 3 = 7, token preserved.
    let (mut state, mut undo, unit_inst) = setup_recruited_magic_familiars(BasicManaColor::Blue);
    setup_simple_combat_at_phase(&mut state, CombatPhase::Block, ENEMY_DIGGERS);

    let events = apply_ok(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ActivateUnit {
            unit_instance_id: unit_inst,
            ability_index: 1,
        },
    );
    assert_eq!(state.players[0].combat_accumulator.block, 7);
    assert_eq!(
        state.players[0].units[0].mana_token.as_ref().map(|t| t.color),
        Some(ManaColor::Blue),
        "mana_token must NOT be consumed on activation"
    );
    assert!(events.iter().any(|e| matches!(
        e,
        GameEvent::UnitActivated {
            effect_description: Some(desc),
            ..
        } if desc == "Block 7 Physical"
    )));

    // Control: Red token gives base Block 4.
    let (mut ctrl_state, mut ctrl_undo, ctrl_inst) =
        setup_recruited_magic_familiars(BasicManaColor::Red);
    setup_simple_combat_at_phase(&mut ctrl_state, CombatPhase::Block, ENEMY_DIGGERS);

    apply_ok(
        &mut ctrl_state,
        &mut ctrl_undo,
        0,
        &LegalAction::ActivateUnit {
            unit_instance_id: ctrl_inst,
            ability_index: 1,
        },
    );
    assert_eq!(ctrl_state.players[0].combat_accumulator.block, 4);
}

#[test]
fn magic_familiars_white_move_and_influence_bonuses_vs_non_matching_control() {
    // White token: Move = 5 and Influence = 5, token preserved.
    let (mut state_move, mut undo_move, inst_move) =
        setup_recruited_magic_familiars(BasicManaColor::White);
    let mut state_inf = state_move.clone();
    let mut undo_inf = undo_move.clone();

    let move_before = state_move.players[0].move_points;
    let events = apply_ok(
        &mut state_move,
        &mut undo_move,
        0,
        &LegalAction::ActivateUnit {
            unit_instance_id: inst_move.clone(),
            ability_index: 2,
        },
    );
    assert!(events.iter().any(|e| matches!(
        e,
        GameEvent::UnitActivated {
            effect_description: Some(desc),
            ..
        } if desc == "Move or Influence 5"
    )));
    apply_ok(
        &mut state_move,
        &mut undo_move,
        0,
        &LegalAction::ResolveChoice { choice_index: 0 },
    );
    assert_eq!(state_move.players[0].move_points - move_before, 5);
    assert_eq!(
        state_move.players[0].units[0].mana_token.as_ref().map(|t| t.color),
        Some(ManaColor::White)
    );

    let inf_before = state_inf.players[0].influence_points;
    apply_ok(
        &mut state_inf,
        &mut undo_inf,
        0,
        &LegalAction::ActivateUnit {
            unit_instance_id: inst_move,
            ability_index: 2,
        },
    );
    apply_ok(
        &mut state_inf,
        &mut undo_inf,
        0,
        &LegalAction::ResolveChoice { choice_index: 1 },
    );
    assert_eq!(state_inf.players[0].influence_points - inf_before, 5);
    assert_eq!(
        state_inf.players[0].units[0].mana_token.as_ref().map(|t| t.color),
        Some(ManaColor::White)
    );

    // Control: Red token gives base Move 3 and base Influence 3.
    let (mut ctrl_move, mut ctrl_undo_move, ctrl_inst) =
        setup_recruited_magic_familiars(BasicManaColor::Red);
    let mut ctrl_inf = ctrl_move.clone();
    let mut ctrl_undo_inf = ctrl_undo_move.clone();

    apply_ok(
        &mut ctrl_move,
        &mut ctrl_undo_move,
        0,
        &LegalAction::ActivateUnit {
            unit_instance_id: ctrl_inst.clone(),
            ability_index: 2,
        },
    );
    apply_ok(
        &mut ctrl_move,
        &mut ctrl_undo_move,
        0,
        &LegalAction::ResolveChoice { choice_index: 0 },
    );
    assert_eq!(ctrl_move.players[0].move_points, 3);

    apply_ok(
        &mut ctrl_inf,
        &mut ctrl_undo_inf,
        0,
        &LegalAction::ActivateUnit {
            unit_instance_id: ctrl_inst,
            ability_index: 2,
        },
    );
    apply_ok(
        &mut ctrl_inf,
        &mut ctrl_undo_inf,
        0,
        &LegalAction::ResolveChoice { choice_index: 1 },
    );
    assert_eq!(ctrl_inf.players[0].influence_points, 3);
}

#[test]
fn magic_familiars_green_heal_bonus_hand_wounds_and_pool_vs_non_matching_control() {
    // Part A: Hand wounds only (3 Wounds + 1 March in hand -> Green heals all 3; Red control heals 2).
    let (mut state, mut undo, unit_inst) = setup_recruited_magic_familiars(BasicManaColor::Green);
    state.players[0].hand = vec![
        CardId::from(CARD_MARCH),
        CardId::from(CARD_WOUND),
        CardId::from(CARD_WOUND),
        CardId::from(CARD_WOUND),
    ];
    let events = apply_ok(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ActivateUnit {
            unit_instance_id: unit_inst,
            ability_index: 3,
        },
    );
    assert_eq!(
        state.players[0]
            .hand
            .iter()
            .filter(|c| c.as_str() == CARD_WOUND)
            .count(),
        0,
        "Green-token Magic Familiars Heal 3 must remove all 3 Wounds from hand"
    );
    assert_eq!(
        state.players[0].units[0].mana_token.as_ref().map(|t| t.color),
        Some(ManaColor::Green),
        "mana_token must NOT be consumed on activation"
    );
    assert!(events.iter().any(|e| matches!(
        e,
        GameEvent::UnitActivated {
            effect_description: Some(desc),
            ..
        } if desc == "Heal 3"
    )));

    let (mut ctrl_state, mut ctrl_undo, ctrl_inst) =
        setup_recruited_magic_familiars(BasicManaColor::Red);
    ctrl_state.players[0].hand = vec![
        CardId::from(CARD_MARCH),
        CardId::from(CARD_WOUND),
        CardId::from(CARD_WOUND),
        CardId::from(CARD_WOUND),
    ];
    apply_ok(
        &mut ctrl_state,
        &mut ctrl_undo,
        0,
        &LegalAction::ActivateUnit {
            unit_instance_id: ctrl_inst,
            ability_index: 3,
        },
    );
    assert_eq!(
        ctrl_state.players[0]
            .hand
            .iter()
            .filter(|c| c.as_str() == CARD_WOUND)
            .count(),
        1,
        "Red-token Magic Familiars Heal 2 must leave 1 of 3 Wounds in hand"
    );

    // Part B: With a wounded unit present, Heal feeds healing_points (Green +3 vs Red +2).
    let (mut pool_state, mut pool_undo, pool_inst) =
        setup_recruited_magic_familiars(BasicManaColor::Green);
    pool_state.players[0].units.push(PlayerUnit {
        instance_id: UnitInstanceId::from(TEST_WOUNDED_UNIT_INSTANCE_ID),
        unit_id: UnitId::from(UNIT_PEASANTS),
        level: 1,
        state: UnitState::Ready,
        wounded: true,
        poisoned: false,
        used_resistance_this_combat: false,
        used_ability_indices: Vec::new(),
        mana_token: None,
    });
    apply_ok(
        &mut pool_state,
        &mut pool_undo,
        0,
        &LegalAction::ActivateUnit {
            unit_instance_id: pool_inst,
            ability_index: 3,
        },
    );
    assert_eq!(pool_state.players[0].healing_points, 3);
    assert_eq!(
        pool_state.players[0].units[0].mana_token.as_ref().map(|t| t.color),
        Some(ManaColor::Green)
    );
}

// =============================================================================
// 4. Bonds of Loyalty, Banner of Command, ClientState, Invocation, Mana Enhancement
// =============================================================================

#[test]
fn magic_familiars_bonds_of_loyalty_and_banner_of_command_require_mana_and_expose_client_token() {
    let mut state = create_solo_game(42, Hero::Norowas);
    place_initial_tiles(&mut state);
    let mut undo = UndoStack::new();
    finish_tactics_solo(&mut state, &mut undo, TACTIC_EARLY_BIRD);

    place_site_at_player(&mut state, 0, SiteType::MagicalGlade, false);
    state.players[0]
        .skills
        .push(SkillId::from(SKILL_NOROWAS_BONDS_OF_LOYALTY));
    state.players[0]
        .play_area
        .push(CardId::from(CARD_BANNER_OF_COMMAND));
    // Fill the single Level-1 normal slot with Peasants so normal recruitment uses Banner of Command
    // temporary slot and Bonds recruitment uses the Bonds slot (-5 => 1 Influence).
    state.players[0].units.push(PlayerUnit {
        instance_id: UnitInstanceId::from(TEST_WOUNDED_UNIT_INSTANCE_ID),
        unit_id: UnitId::from(UNIT_PEASANTS),
        level: 1,
        state: UnitState::Ready,
        wounded: false,
        poisoned: false,
        used_resistance_this_combat: false,
        used_ability_indices: Vec::new(),
        mana_token: None,
    });
    state.offers.units = vec![
        UnitId::from(UNIT_MAGIC_FAMILIARS),
        UnitId::from(UNIT_MAGIC_FAMILIARS),
    ];
    clear_all_player_mana(&mut state, 0);
    state.players[0].influence_points = 7; // 1 (Bonds) + 6 (Banner temporary slot)
    apply_ok(&mut state, &mut undo, 0, &LegalAction::BeginInteraction);

    // With 0 mana, neither Bonds nor Banner slot offers Magic Familiars.
    assert!(!enumerate_legal_actions_with_undo(&state, 0, &undo)
        .actions
        .iter()
        .any(|a| matches!(a, LegalAction::RecruitUnit { .. })));

    // Add 1 Red + 1 Blue token: recruit first into Bonds (1 Inf + Red) and second into Banner slot (6 Inf + Blue).
    push_effect_token(&mut state, 0, ManaColor::Red);
    push_effect_token(&mut state, 0, ManaColor::Blue);

    let bonds_recruit = enumerate_legal_actions_with_undo(&state, 0, &undo)
        .actions
        .into_iter()
        .find(|a| {
            matches!(
                a,
                LegalAction::RecruitUnit {
                    unit_id,
                    offer_index: 0,
                    influence_cost: 1,
                    use_bonds_of_loyalty: true,
                    mana_color: Some(BasicManaColor::Red),
                    ..
                } if unit_id.as_str() == UNIT_MAGIC_FAMILIARS
            )
        })
        .expect("Bonds of Loyalty recruit for Magic Familiars should cost 1 Inf + Red mana");
    apply_ok(&mut state, &mut undo, 0, &bonds_recruit);

    // Decline optional Banner of Command assignment to the Bonds unit so it stays unattached
    // in play_area and provides the temporary command slot for the second Magic Familiars.
    if let Some(ActivePending::Choice(ref choice)) = state.players[0].pending.active {
        let decline_idx = choice.options.len() - 1;
        apply_ok(
            &mut state,
            &mut undo,
            0,
            &LegalAction::ResolveChoice {
                choice_index: decline_idx,
            },
        );
    }

    let banner_recruit = enumerate_legal_actions_with_undo(&state, 0, &undo)
        .actions
        .into_iter()
        .find(|a| {
            matches!(
                a,
                LegalAction::RecruitUnit {
                    unit_id,
                    offer_index: 0,
                    influence_cost: 6,
                    use_bonds_of_loyalty: false,
                    mana_color: Some(BasicManaColor::Blue),
                    ..
                } if unit_id.as_str() == UNIT_MAGIC_FAMILIARS
            )
        })
        .expect("Banner of Command temporary slot recruit for Magic Familiars should cost 6 Inf + Blue mana");
    apply_ok(&mut state, &mut undo, 0, &banner_recruit);

    assert_eq!(state.players[0].influence_points, 0);
    assert!(state.players[0].pure_mana.is_empty());
    assert_eq!(
        state.players[0].units[1].mana_token.as_ref().map(|t| t.color),
        Some(ManaColor::Red)
    );
    assert_eq!(
        state.players[0].units[2].mana_token.as_ref().map(|t| t.color),
        Some(ManaColor::Blue)
    );
    assert_eq!(
        state.players[0].bonds_of_loyalty_unit_instance_id.as_ref(),
        Some(&state.players[0].units[1].instance_id)
    );
    assert!(state.players[0].attached_banners.iter().any(|b| {
        b.banner_id.as_str() == CARD_BANNER_OF_COMMAND
            && b.unit_instance_id == state.players[0].units[2].instance_id
    }));

    // Client projection exposes mana_token for Magic Familiars and None for Peasants.
    let client = to_client_state(&state, &state.players[0].id);
    assert_eq!(client.players[0].units[0].mana_token, None);
    assert_eq!(client.players[0].units[1].mana_token, Some(ManaColor::Red));
    assert_eq!(client.players[0].units[2].mana_token, Some(ManaColor::Blue));
}

#[test]
fn magic_familiars_invocation_immediate_spend_and_mana_enhancement() {
    // Part A: Arythea's Invocation Immediate Red token restricts RecruitUnit to Red only and consumes it.
    let mut state = create_solo_game(42, Hero::Arythea);
    place_initial_tiles(&mut state);
    let mut undo = UndoStack::new();
    finish_tactics_solo(&mut state, &mut undo, TACTIC_EARLY_BIRD);

    place_site_at_player(&mut state, 0, SiteType::MagicalGlade, false);
    state.players[0]
        .skills
        .push(SkillId::from(SKILL_ARYTHEA_INVOCATION));
    state.players[0].hand = vec![CardId::from(CARD_MARCH), CardId::from(CARD_WOUND)];
    state.offers.units = vec![UnitId::from(UNIT_MAGIC_FAMILIARS)];
    clear_all_player_mana(&mut state, 0);
    state.players[0].crystals.blue = 1; // Non-immediate crystal must be excluded during immediate spend.
    state.players[0].influence_points = 5;
    apply_ok(&mut state, &mut undo, 0, &LegalAction::BeginInteraction);
    // Play March sideways (+1 Influence => 6) so only the Wound remains in hand for Invocation.
    apply_ok(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardSideways {
            hand_index: 0,
            card_id: CardId::from(CARD_MARCH),
            sideways_as: SidewaysAs::Influence,
        },
    );

    // Wound -> Invocation offers Immediate Red (only usable basic color during Day).
    apply_ok(
        &mut state,
        &mut undo,
        0,
        &LegalAction::UseSkill {
            skill_id: SkillId::from(SKILL_ARYTHEA_INVOCATION),
        },
    );
    assert!(state.players[0].has_immediate_spend_mana());

    let immediate_recruits: Vec<_> = enumerate_legal_actions_with_undo(&state, 0, &undo)
        .actions
        .into_iter()
        .filter(|a| matches!(a, LegalAction::RecruitUnit { .. }))
        .collect();
    assert_eq!(
        immediate_recruits,
        vec![LegalAction::RecruitUnit {
            unit_id: UnitId::from(UNIT_MAGIC_FAMILIARS),
            offer_index: 0,
            influence_cost: 6,
            use_bonds_of_loyalty: false,
            discount_reputation_penalty: 0,
            mana_color: Some(BasicManaColor::Red),
        }],
        "During Immediate Red spend, only Red Magic Familiars recruit (not Blue crystal) may be offered"
    );

    apply_ok(&mut state, &mut undo, 0, &immediate_recruits[0]);
    assert!(!state.players[0].has_immediate_spend_mana());
    assert_eq!(state.players[0].crystals.blue, 1);
    assert_eq!(
        state.players[0].units[0].mana_token.as_ref().map(|t| t.color),
        Some(ManaColor::Red)
    );

    // Part B: Krang's Mana Enhancement triggers on basic mana spent to recruit Magic Familiars.
    let mut k_state = create_solo_game(42, Hero::Krang);
    place_initial_tiles(&mut k_state);
    let mut k_undo = UndoStack::new();
    finish_tactics_solo(&mut k_state, &mut k_undo, TACTIC_EARLY_BIRD);

    place_site_at_player(&mut k_state, 0, SiteType::MagicalGlade, false);
    k_state.players[0]
        .skills
        .push(SkillId::from(SKILL_KRANG_MANA_ENHANCEMENT));
    k_state.offers.units = vec![UnitId::from(UNIT_MAGIC_FAMILIARS)];
    clear_all_player_mana(&mut k_state, 0);
    push_effect_token(&mut k_state, 0, ManaColor::Green);
    k_state.players[0].influence_points = 6;
    apply_ok(&mut k_state, &mut k_undo, 0, &LegalAction::BeginInteraction);

    recruit_magic_familiars_with_color(&mut k_state, &mut k_undo, BasicManaColor::Green);
    assert_eq!(
        k_state.players[0].crystals.green, 1,
        "Mana Enhancement must grant a Green crystal when spending Green mana to recruit Magic Familiars"
    );
}

// =============================================================================
// 5. HigherLevelDraft (Shades of Tezla) & Combat Search pruning parity
// =============================================================================

#[test]
fn magic_familiars_higher_level_draft_requires_crystal_places_token_and_supports_undo() {
    let mut cfg = solo_conquest();
    apply_higher_level_variant(&mut cfg, 2, None).unwrap();
    let mut state = create_solo_game_with_scenario(42, Hero::Norowas, cfg, SCENARIO_SOLO_CONQUEST);
    place_initial_tiles(&mut state);
    let mut undo = UndoStack::new();

    // Finish the Level-2 skill pick to enter HigherLevelDraft.
    while matches!(
        state.players[0].pending.active,
        Some(ActivePending::LevelUpReward(ref r)) if r.phase == LevelUpRewardPhase::SelectSkill
    ) {
        let pick = enumerate_legal_actions(&state, 0)
            .actions
            .into_iter()
            .find(|a| {
                matches!(
                    a,
                    LegalAction::ChooseLevelUpSkill {
                        from_common_pool: false,
                        ..
                    }
                )
            })
            .expect("drawn skill pick");
        apply_ok(&mut state, &mut undo, 0, &pick);
    }

    // Inject Magic Familiars + Peasants into the personal draft pool and clear crystals.
    if let Some(ActivePending::HigherLevelDraft(ref mut draft)) = state.players[0].pending.active {
        draft.drawn_units = vec![
            UnitId::from(UNIT_MAGIC_FAMILIARS),
            UnitId::from(UNIT_PEASANTS),
        ];
        draft.influence_remaining = 12;
    } else {
        panic!("expected HigherLevelDraft pending");
    }
    state.players[0].crystals = Crystals::default();

    // 1. With 0 crystals, Peasants (index 1) is offered, but Magic Familiars (index 0) is NOT.
    let actions_no_crystals = enumerate_legal_actions_with_undo(&state, 0, &undo).actions;
    assert!(
        !actions_no_crystals.iter().any(|a| matches!(
            a,
            LegalAction::ResolveHigherLevelDraft {
                action: HigherLevelDraftAction::BuyUnit { index: 0, .. }
            }
        )),
        "Magic Familiars must NOT be draftable with 0 crystals"
    );
    assert!(actions_no_crystals.contains(&LegalAction::ResolveHigherLevelDraft {
        action: HigherLevelDraftAction::BuyUnit {
            index: 1,
            mana_color: None,
        },
    }));

    // Direct BuyUnit with mana_color: None or missing crystal must be rejected without mutating draft.
    let epoch = state.action_epoch;
    assert!(apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ResolveHigherLevelDraft {
            action: HigherLevelDraftAction::BuyUnit {
                index: 0,
                mana_color: None,
            },
        },
        epoch,
    )
    .is_err());
    assert!(apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ResolveHigherLevelDraft {
            action: HigherLevelDraftAction::BuyUnit {
                index: 0,
                mana_color: Some(BasicManaColor::White),
            },
        },
        epoch,
    )
    .is_err());
    assert!(state.players[0].units.is_empty());

    // 2. Buy a White crystal for 3 Influence (leaving 9 >= 6 Influence) -> unlocks BuyUnit(0, White).
    apply_ok(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ResolveHigherLevelDraft {
            action: HigherLevelDraftAction::BuyCrystal {
                color: BasicManaColor::White,
            },
        },
    );
    let draft_mf = LegalAction::ResolveHigherLevelDraft {
        action: HigherLevelDraftAction::BuyUnit {
            index: 0,
            mana_color: Some(BasicManaColor::White),
        },
    };
    assert!(enumerate_legal_actions_with_undo(&state, 0, &undo)
        .actions
        .contains(&draft_mf));

    apply_ok(&mut state, &mut undo, 0, &draft_mf);
    assert_eq!(state.players[0].crystals.white, 0);
    assert_eq!(state.players[0].units.len(), 1);
    assert_eq!(state.players[0].units[0].unit_id.as_str(), UNIT_MAGIC_FAMILIARS);
    assert_eq!(
        state.players[0].units[0].mana_token.as_ref().map(|t| t.color),
        Some(ManaColor::White)
    );

    // 3. Undo inside HigherLevelDraft restores the White crystal, Influence, and drawn unit.
    apply_ok(&mut state, &mut undo, 0, &LegalAction::Undo);
    assert_eq!(state.players[0].crystals.white, 1);
    assert!(state.players[0].units.is_empty());
    assert!(matches!(
        state.players[0].pending.active,
        Some(ActivePending::HigherLevelDraft(ref d)) if d.influence_remaining == 9 && d.drawn_units.len() == 2
    ));

    // Re-buy Magic Familiars with White crystal, finish draft, and verify Round 1 works immediately
    // with the White Move bonus (no Round 1 maintenance).
    apply_ok(&mut state, &mut undo, 0, &draft_mf);
    apply_ok(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ResolveHigherLevelDraft {
            action: HigherLevelDraftAction::Finish,
        },
    );
    assert_eq!(state.round, 1);
    assert_eq!(state.round_phase, RoundPhase::TacticsSelection);
    assert!(
        state.players[0].pending.active.is_none(),
        "Drafting Magic Familiars pre-game must NOT trigger extra Round 1 maintenance"
    );

    finish_tactics_solo(&mut state, &mut undo, TACTIC_EARLY_BIRD);
    let mf_inst = state.players[0].units[0].instance_id.clone();
    apply_ok(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ActivateUnit {
            unit_instance_id: mf_inst,
            ability_index: 2,
        },
    );
    apply_ok(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ResolveChoice { choice_index: 0 },
    );
    assert_eq!(
        state.players[0].move_points, 5,
        "Drafted Magic Familiars with White token must immediately grant Move 5 in Round 1"
    );
}

#[test]
fn combat_search_does_not_prune_red_token_magic_familiars_lethal_attack() {
    let (mut state, _undo, _unit_inst) = setup_recruited_magic_familiars(BasicManaColor::Red);
    state.players[0].hand.clear();
    setup_simple_combat_at_phase(
        &mut state,
        CombatPhase::Attack,
        mk_data::enemies::ENEMY_SWORDSMEN,
    );
    // Swordsmen has Armor 5 (greater than base Attack 3, equal to Red-boosted Attack 5).
    let def = mk_data::enemies::get_enemy(mk_data::enemies::ENEMY_SWORDSMEN).unwrap();
    assert_eq!(def.armor, 5);
    assert!(def.fame > 0);

    let result = search_combat(&state, &CombatSearchConfig::default());
    assert_eq!(
        result.fame_gained, def.fame,
        "combat_search must find lethal Attack 5 kill with Red-token Magic Familiars instead of pruning at base Attack 3"
    );

    // Control: changing only the token color to Blue drops Attack to 3 (< Armor 5) -> 0 fame.
    state.players[0].units[0].mana_token.as_mut().unwrap().color = ManaColor::Blue;
    let ctrl_result = search_combat(&state, &CombatSearchConfig::default());
    assert_eq!(
        ctrl_result.fame_gained, 0,
        "Blue-token Magic Familiars (Attack 3) cannot defeat Armor 5 Swordsmen alone"
    );
}
