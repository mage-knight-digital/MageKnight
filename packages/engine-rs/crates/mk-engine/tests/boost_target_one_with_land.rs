use mk_data::cards::{
    get_card, CARD_BRAEVALAR_ONE_WITH_THE_LAND, CARD_CONCENTRATION, CARD_DETERMINATION,
    CARD_GOLDYX_WILL_FOCUS, CARD_MARCH, CARD_NOROWAS_REJUVENATE, CARD_PROMISE, CARD_RAGE,
    CARD_SWIFTNESS, CARD_TRANQUILITY, CARD_WOUND,
};
use mk_data::enemies::{ENEMY_DIGGERS, ENEMY_ORC_STONETHROWERS};
use mk_data::enemy_piles::format_enemy_token_id;
use mk_data::scenarios::{
    first_reconnaissance, full_conquest_2p, SCENARIO_FIRST_RECONNAISSANCE,
    SCENARIO_FULL_CONQUEST_2P,
};
use mk_data::tactics::TACTIC_GREAT_START;
use mk_engine::{
    action_pipeline::apply_checked_action,
    combat::{execute_enter_combat, EnterCombatOptions},
    legal_actions::enumerate_legal_actions_with_undo,
    setup::{
        create_multiplayer_game, create_solo_game, create_solo_game_with_scenario,
        place_initial_tiles,
    },
    undo::UndoStack,
};
use mk_types::{
    effect::CardEffect,
    enums::{
        BasicManaColor, CombatPhase, Hero, ManaColor, PvpDefenderAttendance, RoundPhase,
        SidewaysAs, Terrain, TileId, TimeOfDay,
    },
    hex::HexCoord,
    ids::{CardId, EnemyTokenId, PlayerId},
    legal_action::LegalAction as A,
    pending::{ActivePending, ChoiceResolution, PendingChoice},
    scoring::ExpansionId,
    state::{GameState, HexState, ManaToken, ManaTokenSource, PlayerFlags},
};

const TEST_PVP_PLAYER_0_ID: &str = "player_0";
const TEST_PVP_PLAYER_1_ID: &str = "player_1";

fn checked(state: &mut GameState, undo: &mut UndoStack, action: &A) {
    let epoch = state.action_epoch;
    apply_checked_action(state, undo, 0, action, epoch)
        .unwrap_or_else(|err| panic!("checked action {action:?} failed: {err:?}"));
}

fn checked_for(state: &mut GameState, undo: &mut UndoStack, player_idx: usize, action: &A) {
    let epoch = state.action_epoch;
    apply_checked_action(state, undo, player_idx, action, epoch)
        .unwrap_or_else(|err| panic!("checked action {action:?} for p{player_idx} failed: {err:?}"));
}

fn legal_actions(state: &GameState, undo: &UndoStack) -> Vec<A> {
    enumerate_legal_actions_with_undo(state, 0, undo).actions
}

fn legal_actions_for(state: &GameState, undo: &UndoStack, player_idx: usize) -> Vec<A> {
    enumerate_legal_actions_with_undo(state, player_idx, undo).actions
}

fn resolve_choice_indices(state: &GameState, undo: &UndoStack) -> Vec<usize> {
    legal_actions(state, undo)
        .into_iter()
        .filter_map(|a| match a {
            A::ResolveChoice { choice_index } => Some(choice_index),
            _ => None,
        })
        .collect()
}

fn find_checked(state: &GameState, undo: &UndoStack, pred: impl Fn(&A) -> bool) -> A {
    let all = legal_actions(state, undo);
    all.iter()
        .find(|a| pred(a))
        .cloned()
        .unwrap_or_else(|| panic!("expected matching legal action; available: {all:?}"))
}

fn push_token(state: &mut GameState, player_idx: usize, color: ManaColor) {
    state.players[player_idx].pure_mana.push(ManaToken {
        color,
        source: ManaTokenSource::Effect,
        cannot_power_spells: false,
    });
}

fn hand_wounds(state: &GameState) -> usize {
    state.players[0]
        .hand
        .iter()
        .filter(|c| c.as_str() == CARD_WOUND)
        .count()
}

fn setup_solo_turn(seed: u32, hero: Hero) -> (GameState, UndoStack) {
    let mut cfg = first_reconnaissance();
    cfg.enabled_expansions = vec![ExpansionId::LostLegion, ExpansionId::ShadesOfTezla];
    let mut state = create_solo_game_with_scenario(seed, hero, cfg, SCENARIO_FIRST_RECONNAISSANCE);
    place_initial_tiles(&mut state);
    let mut undo = UndoStack::new();
    checked(
        &mut state,
        &mut undo,
        &A::SelectTactic {
            tactic_id: TACTIC_GREAT_START.into(),
        },
    );
    (state, undo)
}

fn advance_combat_to_phase(state: &mut GameState, undo: &mut UndoStack, target_phase: CombatPhase) {
    while state.combat.as_ref().unwrap().phase != target_phase {
        let phase = state.combat.as_ref().unwrap().phase;
        if phase == CombatPhase::AssignDamage {
            if let Some(assign) = legal_actions(state, undo)
                .into_iter()
                .find(|a| matches!(a, A::AssignDamageToHero { .. }))
            {
                checked(state, undo, &assign);
            } else {
                checked(state, undo, &A::EndCombatPhase);
            }
        } else {
            checked(state, undo, &A::EndCombatPhase);
        }
    }
}

fn setup_solo_combat(
    seed: u32,
    hero: Hero,
    enemies: &[&str],
    target_phase: CombatPhase,
) -> (GameState, UndoStack) {
    let (mut state, mut undo) = setup_solo_turn(seed, hero);
    let tokens: Vec<EnemyTokenId> = enemies
        .iter()
        .enumerate()
        .map(|(i, id)| EnemyTokenId::from(format_enemy_token_id(id, (i + 1) as u32)))
        .collect();
    execute_enter_combat(
        &mut state,
        0,
        &tokens,
        false,
        None,
        EnterCombatOptions::default(),
    )
    .expect("enter combat");
    advance_combat_to_phase(&mut state, &mut undo, target_phase);
    (state, undo)
}

fn setup_solo_combat_attack_after_clean_block(seed: u32, hero: Hero) -> (GameState, UndoStack) {
    let (mut state, mut undo) =
        setup_solo_combat(seed, hero, &[ENEMY_DIGGERS], CombatPhase::Block);
    state.source.dice.clear();
    state.players[0].pure_mana.clear();
    push_token(&mut state, 0, ManaColor::Blue);
    state.players[0].hand = vec![CardId::from(CARD_DETERMINATION)];
    let play_det = find_checked(&state, &undo, |a| {
        matches!(a, A::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_DETERMINATION)
    });
    checked(&mut state, &mut undo, &play_det);
    let declare_block = find_checked(&state, &undo, |a| matches!(a, A::DeclareBlock { .. }));
    checked(&mut state, &mut undo, &declare_block);
    advance_combat_to_phase(&mut state, &mut undo, CombatPhase::Attack);
    assert_eq!(state.combat.as_ref().unwrap().phase, CombatPhase::Attack);
    (state, undo)
}

fn setup_braevalar_seed31_combat_block() -> (GameState, UndoStack) {
    // Pure zero-injection `from_setup` legal trace (Seed 31, Braevalar, First Reconnaissance Turn 1).
    let mut state = create_solo_game(31, Hero::Braevalar);
    place_initial_tiles(&mut state);
    let mut undo = UndoStack::new();
    checked(
        &mut state,
        &mut undo,
        &A::SelectTactic {
            tactic_id: TACTIC_GREAT_START.into(),
        },
    );

    let trace = [
        A::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_MARCH),
        },
        A::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_SWIFTNESS),
        },
        A::Move {
            target: HexCoord::new(1, -1),
            cost: 3,
        },
        A::PlayCardBasic {
            hand_index: 4,
            card_id: CardId::from(CARD_SWIFTNESS),
        },
        A::Move {
            target: HexCoord::new(2, -2),
            cost: 2,
        },
        A::ChallengeRampaging {
            hex: HexCoord::new(3, -3),
        },
        A::EndCombatPhase,
    ];
    for act in &trace {
        checked(&mut state, &mut undo, act);
    }
    assert_eq!(state.combat.as_ref().unwrap().phase, CombatPhase::Block);
    (state, undo)
}

#[test]
fn boost_target_keeps_one_with_the_land_selectable_in_combat_block_from_setup() {
    let (mut state, mut undo) = setup_braevalar_seed31_combat_block();
    checked(
        &mut state,
        &mut undo,
        &A::PlayCardPowered {
            hand_index: 2,
            card_id: CardId::from(CARD_CONCENTRATION),
            mana_color: Some(BasicManaColor::Green),
        },
    );

    let (eligible_count, owtl_opt) = match &state.players[0].pending.active {
        Some(ActivePending::Choice(pc)) => match &pc.resolution {
            ChoiceResolution::BoostTarget {
                eligible_hand_indices,
            } => (
                eligible_hand_indices.len(),
                eligible_hand_indices
                    .iter()
                    .position(|&hi| {
                        state.players[0].hand[hi].as_str() == CARD_BRAEVALAR_ONE_WITH_THE_LAND
                    })
                    .expect("One With the Land must be in BoostTarget eligible_hand_indices"),
            ),
            other => panic!("expected BoostTarget, got {other:?}"),
        },
        other => panic!("expected BoostTarget pending, got {other:?}"),
    };
    assert!(
        eligible_count >= 2,
        "Seed 31 must exercise multi-target BoostTarget (found {eligible_count})"
    );

    let actions = legal_actions(&state, &undo);
    assert!(
        actions.contains(&A::ResolveChoice {
            choice_index: owtl_opt,
        }),
        "from_setup Seed 31: One With the Land (option {owtl_opt}) must remain selectable in BoostTarget during Combat Block; legal actions: {actions:?}"
    );

    checked(
        &mut state,
        &mut undo,
        &A::ResolveChoice {
            choice_index: owtl_opt,
        },
    );
    assert!(state.players[0].pending.active.is_none());
    // Tile hex (2, -2) on Seed 31 is Plains (Day cost 2) + Concentration (+2) = Fire Block 4.
    assert_eq!(state.players[0].combat_accumulator.block, 4);
    assert_eq!(state.players[0].combat_accumulator.block_elements.fire, 4);
}

#[test]
fn control_from_setup_boost_target_single_one_with_the_land_matches_multi_target() {
    // 1-variable control on identical Seed 31: play non-OWTL/Concentration cards sideways first.
    let (mut state, mut undo) = setup_braevalar_seed31_combat_block();
    loop {
        let maybe_sw = legal_actions(&state, &undo).into_iter().find(|a| match a {
            A::PlayCardSideways {
                card_id,
                sideways_as: SidewaysAs::Block,
                ..
            } => !matches!(
                card_id.as_str(),
                CARD_CONCENTRATION | CARD_BRAEVALAR_ONE_WITH_THE_LAND
            ),
            _ => false,
        });
        if let Some(sw) = maybe_sw {
            checked(&mut state, &mut undo, &sw);
        } else {
            break;
        }
    }

    let block_before = state.players[0].combat_accumulator.block;
    let play_conc = find_checked(&state, &undo, |a| {
        matches!(a, A::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_CONCENTRATION)
    });
    checked(&mut state, &mut undo, &play_conc);

    assert!(state.players[0].pending.active.is_none());
    assert_eq!(state.players[0].combat_accumulator.block, block_before + 4);
    assert_eq!(state.players[0].combat_accumulator.block_elements.fire, 4);
}

#[test]
fn boost_target_concentration_and_will_focus_offer_one_with_the_land_with_determination_in_block() {
    for (booster, hero, boost_bonus) in [
        (CARD_CONCENTRATION, Hero::Braevalar, 2u32),
        (CARD_GOLDYX_WILL_FOCUS, Hero::Goldyx, 3u32),
    ] {
        for (time_of_day, terrain, terrain_cost) in [
            (TimeOfDay::Day, Terrain::Plains, 2u32),
            (TimeOfDay::Night, Terrain::Forest, 5u32),
        ] {
            let expected_owtl_block = terrain_cost + boost_bonus;
            let expected_det_block = 5 + boost_bonus;

            // Multi-target (2 targets + Wound in hand): both targets legal; picking OWTL grants
            // boosted Fire (Day) or Ice (Night) Block and never offers or executes Heal 2.
            {
                let (mut state, mut undo) =
                    setup_solo_combat(320, hero, &[ENEMY_DIGGERS], CombatPhase::Block);
                state.time_of_day = time_of_day;
                let pos = state.players[0].position.unwrap();
                state.map.hexes.get_mut(&pos.key()).unwrap().terrain = terrain;
                state.source.dice.clear();
                state.players[0].pure_mana.clear();
                push_token(&mut state, 0, ManaColor::Green);
                state.players[0].hand = vec![
                    CardId::from(booster),
                    CardId::from(CARD_BRAEVALAR_ONE_WITH_THE_LAND),
                    CardId::from(CARD_DETERMINATION),
                    CardId::from(CARD_WOUND),
                ];

                let play_booster = find_checked(&state, &undo, |a| {
                    matches!(a, A::PlayCardPowered { card_id, .. } if card_id.as_str() == booster)
                });
                checked(&mut state, &mut undo, &play_booster);

                assert_eq!(
                    resolve_choice_indices(&state, &undo),
                    vec![0, 1],
                    "{booster} ({time_of_day:?}, {terrain:?}): both One With the Land (0) and Determination (1) must be selectable"
                );

                // Verify selecting Determination (index 1) on a cloned branch gives boosted Block.
                let mut det_state = state.clone();
                let mut det_undo = undo.clone();
                checked(&mut det_state, &mut det_undo, &A::ResolveChoice { choice_index: 1 });
                assert!(det_state.players[0].pending.active.is_none());
                assert_eq!(det_state.players[0].combat_accumulator.block, expected_det_block);

                // Select One With the Land (index 0): auto-resolves boosted Terrain Block, never heals.
                checked(&mut state, &mut undo, &A::ResolveChoice { choice_index: 0 });
                assert!(state.players[0].pending.active.is_none());
                assert_eq!(state.players[0].combat_accumulator.block, expected_owtl_block);
                match time_of_day {
                    TimeOfDay::Day => {
                        assert_eq!(
                            state.players[0].combat_accumulator.block_elements.fire,
                            expected_owtl_block
                        );
                        assert_eq!(state.players[0].combat_accumulator.block_elements.ice, 0);
                    }
                    TimeOfDay::Night => {
                        assert_eq!(
                            state.players[0].combat_accumulator.block_elements.ice,
                            expected_owtl_block
                        );
                        assert_eq!(state.players[0].combat_accumulator.block_elements.fire, 0);
                    }
                }
                assert_eq!(hand_wounds(&state), 1, "hand Wound must remain untouched in combat");
                assert_eq!(
                    state.players[0].hand,
                    vec![CardId::from(CARD_DETERMINATION), CardId::from(CARD_WOUND)]
                );
            }

            // Matched 1-target auto-select control: removing only Determination yields identical block.
            {
                let (mut state, mut undo) =
                    setup_solo_combat(320, hero, &[ENEMY_DIGGERS], CombatPhase::Block);
                state.time_of_day = time_of_day;
                let pos = state.players[0].position.unwrap();
                state.map.hexes.get_mut(&pos.key()).unwrap().terrain = terrain;
                state.source.dice.clear();
                state.players[0].pure_mana.clear();
                push_token(&mut state, 0, ManaColor::Green);
                state.players[0].hand = vec![
                    CardId::from(booster),
                    CardId::from(CARD_BRAEVALAR_ONE_WITH_THE_LAND),
                    CardId::from(CARD_WOUND),
                ];

                let play_booster = find_checked(&state, &undo, |a| {
                    matches!(a, A::PlayCardPowered { card_id, .. } if card_id.as_str() == booster)
                });
                checked(&mut state, &mut undo, &play_booster);

                assert!(state.players[0].pending.active.is_none());
                assert_eq!(state.players[0].combat_accumulator.block, expected_owtl_block);
                assert_eq!(hand_wounds(&state), 1);
            }
        }
    }
}

#[test]
fn boost_target_one_with_the_land_vs_cumbersome_opens_inner_choice_without_heal() {
    // Against a Cumbersome enemy in Block phase, both Move (usable as Cumbersome reduction)
    // and TerrainBasedBlock are legal inner options, while Heal 2 must never be offered.
    let (mut state, mut undo) = setup_solo_combat(
        321,
        Hero::Braevalar,
        &[ENEMY_ORC_STONETHROWERS],
        CombatPhase::Block,
    );
    let pos = state.players[0].position.unwrap();
    state.map.hexes.get_mut(&pos.key()).unwrap().terrain = Terrain::Plains;
    state.source.dice.clear();
    state.players[0].pure_mana.clear();
    push_token(&mut state, 0, ManaColor::Green);
    state.players[0].hand = vec![
        CardId::from(CARD_CONCENTRATION),
        CardId::from(CARD_BRAEVALAR_ONE_WITH_THE_LAND),
        CardId::from(CARD_DETERMINATION),
        CardId::from(CARD_WOUND),
    ];

    let play_conc = find_checked(&state, &undo, |a| {
        matches!(a, A::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_CONCENTRATION)
    });
    checked(&mut state, &mut undo, &play_conc);
    assert_eq!(resolve_choice_indices(&state, &undo), vec![0, 1]);

    // Select One With the Land from BoostTarget -> opens inner Standard Choice [Move 6, TerrainBlock +2].
    checked(&mut state, &mut undo, &A::ResolveChoice { choice_index: 0 });
    match &state.players[0].pending.active {
        Some(ActivePending::Choice(pc)) => {
            assert!(matches!(pc.resolution, ChoiceResolution::Standard));
            assert_eq!(
                pc.card_id,
                Some(CardId::from(CARD_BRAEVALAR_ONE_WITH_THE_LAND))
            );
            assert!(
                matches!(
                    pc.options.as_slice(),
                    [
                        CardEffect::GainMove { amount: 6 },
                        CardEffect::TerrainBasedBlock { bonus: 2 },
                    ]
                ),
                "inner One With the Land choice in combat must omit GainHealing; got {:?}",
                pc.options
            );
        }
        other => panic!("expected inner Standard Choice from One With the Land, got {other:?}"),
    }
    assert_eq!(resolve_choice_indices(&state, &undo), vec![0, 1]);

    // Branch A: pick Move 6.
    let mut move_state = state.clone();
    let mut move_undo = undo.clone();
    checked(&mut move_state, &mut move_undo, &A::ResolveChoice { choice_index: 0 });
    assert!(move_state.players[0].pending.active.is_none());
    assert_eq!(move_state.players[0].move_points, 6);
    assert_eq!(hand_wounds(&move_state), 1);

    // Branch B: pick TerrainBasedBlock (+2) -> Fire Block 4.
    checked(&mut state, &mut undo, &A::ResolveChoice { choice_index: 1 });
    assert!(state.players[0].pending.active.is_none());
    assert_eq!(state.players[0].combat_accumulator.block, 4);
    assert_eq!(state.players[0].combat_accumulator.block_elements.fire, 4);
    assert_eq!(hand_wounds(&state), 1);
}

#[test]
fn inner_standard_choice_still_prunes_gain_healing_in_combat_block() {
    let (mut state, undo) =
        setup_solo_combat(322, Hero::Braevalar, &[ENEMY_DIGGERS], CombatPhase::Block);
    state.players[0].hand = vec![CardId::from(CARD_WOUND)];
    state.players[0].pending.active = Some(ActivePending::Choice(PendingChoice {
        card_id: Some(CardId::from(CARD_BRAEVALAR_ONE_WITH_THE_LAND)),
        skill_id: None,
        unit_instance_id: None,
        options: vec![
            CardEffect::GainHealing { amount: 2 },
            CardEffect::TerrainBasedBlock { bonus: 2 },
        ],
        continuation: Vec::new(),
        movement_bonus_applied: false,
        resolution: ChoiceResolution::Standard,
    }));

    assert_eq!(
        resolve_choice_indices(&state, &undo),
        vec![1],
        "inner Standard Choice must always prune GainHealing in combat even when card_id is One With the Land"
    );
}

#[test]
fn control_healing_only_choice_cards_and_attack_phase_one_with_the_land_stay_pruned() {
    // 1. Gameplay control: Tranquility + Rage in Attack phase excludes Tranquility, auto-selects Rage.
    {
        let (mut state, mut undo) = setup_solo_combat_attack_after_clean_block(323, Hero::Arythea);
        state.source.dice.clear();
        state.players[0].pure_mana.clear();
        push_token(&mut state, 0, ManaColor::Green);
        state.players[0].hand = vec![
            CardId::from(CARD_CONCENTRATION),
            CardId::from(CARD_TRANQUILITY),
            CardId::from(CARD_RAGE),
            CardId::from(CARD_WOUND),
        ];

        let play_conc = find_checked(&state, &undo, |a| {
            matches!(a, A::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_CONCENTRATION)
        });
        checked(&mut state, &mut undo, &play_conc);
        assert!(state.players[0].pending.active.is_none());
        assert_eq!(state.players[0].combat_accumulator.attack.normal, 6);
        assert!(state.players[0]
            .hand
            .iter()
            .any(|c| c.as_str() == CARD_TRANQUILITY));
    }

    // 2. Direct BoostTarget enumeration control: Tranquility / Rejuvenate (no CardCategory::Combat)
    //    must STILL be pruned in Combat Block even if placed in a BoostTarget pending choice.
    for healing_card_id in [CARD_TRANQUILITY, CARD_NOROWAS_REJUVENATE] {
        let (mut state, undo) =
            setup_solo_combat(324, Hero::Braevalar, &[ENEMY_DIGGERS], CombatPhase::Block);
        state.players[0].hand = vec![
            CardId::from(healing_card_id),
            CardId::from(CARD_DETERMINATION),
            CardId::from(CARD_WOUND),
        ];
        let healing_eff = get_card(healing_card_id).unwrap().powered_effect;
        let det_eff = get_card(CARD_DETERMINATION).unwrap().powered_effect;
        state.players[0].pending.active = Some(ActivePending::Choice(PendingChoice {
            card_id: Some(CardId::from(CARD_CONCENTRATION)),
            skill_id: None,
            unit_instance_id: None,
            options: vec![healing_eff, det_eff],
            continuation: Vec::new(),
            movement_bonus_applied: false,
            resolution: ChoiceResolution::BoostTarget {
                eligible_hand_indices: vec![0, 1],
            },
        }));

        assert_eq!(
            resolve_choice_indices(&state, &undo),
            vec![1],
            "{healing_card_id} lacks CardCategory::Combat and must stay pruned in BoostTarget during combat"
        );
    }

    // 3. Gameplay control: One With the Land + Rage in Combat Attack excludes OWTL, auto-selects Rage.
    {
        let (mut state, mut undo) =
            setup_solo_combat_attack_after_clean_block(325, Hero::Braevalar);
        state.source.dice.clear();
        state.players[0].pure_mana.clear();
        push_token(&mut state, 0, ManaColor::Green);
        state.players[0].hand = vec![
            CardId::from(CARD_CONCENTRATION),
            CardId::from(CARD_BRAEVALAR_ONE_WITH_THE_LAND),
            CardId::from(CARD_RAGE),
        ];

        let play_conc = find_checked(&state, &undo, |a| {
            matches!(a, A::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_CONCENTRATION)
        });
        checked(&mut state, &mut undo, &play_conc);
        assert!(state.players[0].pending.active.is_none());
        assert_eq!(state.players[0].combat_accumulator.attack.normal, 6);
        assert_eq!(
            state.players[0].hand,
            vec![CardId::from(CARD_BRAEVALAR_ONE_WITH_THE_LAND)]
        );
    }

    // 4. Direct BoostTarget enumeration control: One With the Land in Combat Attack is STILL pruned
    //    because none of its branches are useful in Attack phase.
    {
        let (mut state, undo) = setup_solo_combat_attack_after_clean_block(326, Hero::Braevalar);
        state.players[0].hand = vec![
            CardId::from(CARD_BRAEVALAR_ONE_WITH_THE_LAND),
            CardId::from(CARD_RAGE),
        ];
        let owtl_eff = get_card(CARD_BRAEVALAR_ONE_WITH_THE_LAND)
            .unwrap()
            .powered_effect;
        let rage_eff = get_card(CARD_RAGE).unwrap().powered_effect;
        state.players[0].pending.active = Some(ActivePending::Choice(PendingChoice {
            card_id: Some(CardId::from(CARD_CONCENTRATION)),
            skill_id: None,
            unit_instance_id: None,
            options: vec![owtl_eff, rage_eff],
            continuation: Vec::new(),
            movement_bonus_applied: false,
            resolution: ChoiceResolution::BoostTarget {
                eligible_hand_indices: vec![0, 1],
            },
        }));

        assert_eq!(
            resolve_choice_indices(&state, &undo),
            vec![1],
            "One With the Land must stay pruned in BoostTarget during Combat Attack"
        );
    }
}

#[test]
fn control_boost_target_outside_combat_preserves_interaction_pruning() {
    let (mut state, mut undo) = setup_solo_turn(327, Hero::Braevalar);
    state.source.dice.clear();
    state.players[0].pure_mana.clear();
    push_token(&mut state, 0, ManaColor::Green);
    state.players[0].hand = vec![
        CardId::from(CARD_CONCENTRATION),
        CardId::from(CARD_PROMISE),
        CardId::from(CARD_MARCH),
    ];

    let play_conc = find_checked(&state, &undo, |a| {
        matches!(a, A::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_CONCENTRATION)
    });
    checked(&mut state, &mut undo, &play_conc);

    // Outside site interaction: Promise (0, Influence-only) pruned, March (1) offered.
    assert_eq!(resolve_choice_indices(&state, &undo), vec![1]);

    // During site interaction: March (1, Move-only) pruned, Promise (0) offered.
    state.players[0].flags.insert(PlayerFlags::IS_INTERACTING);
    assert_eq!(resolve_choice_indices(&state, &undo), vec![0]);
}

#[test]
fn pvp_combat_block_boost_target_offers_one_with_the_land_alongside_determination() {
    let mut state = create_multiplayer_game(
        328,
        &[Hero::Arythea, Hero::Braevalar],
        full_conquest_2p(),
        SCENARIO_FULL_CONQUEST_2P,
    );
    place_initial_tiles(&mut state);
    state.source.dice.clear();
    state.round_phase = RoundPhase::PlayerTurns;
    state.time_of_day = TimeOfDay::Day;
    state.current_player_index = state
        .turn_order
        .iter()
        .position(|id| id.as_str() == TEST_PVP_PLAYER_0_ID)
        .unwrap() as u32;
    for p in &mut state.players {
        p.pending = Default::default();
        p.hand = vec![CardId::from(CARD_MARCH), CardId::from(CARD_RAGE)];
        p.deck = vec![CardId::from(CARD_MARCH), CardId::from(CARD_DETERMINATION)];
        p.pure_mana.clear();
        p.crystals = Default::default();
    }
    let origin = HexCoord::new(0, 0);
    let combat_hex = HexCoord::new(1, 0);
    for coord in [origin, combat_hex] {
        state.map.hexes.insert(
            coord.key(),
            HexState {
                coord,
                terrain: Terrain::Plains,
                tile_id: TileId::StartingA,
                site: None,
                enemies: Default::default(),
                rampaging_enemies: Default::default(),
                shield_tokens: Vec::new(),
                ruins_token: None,
            },
        );
    }
    state.players[0].last_move_from = Some(origin);
    state.players[0].position = Some(combat_hex);
    state.players[0].turn_move_history = vec![origin, combat_hex];
    state.players[1].position = Some(combat_hex);

    let mut undo = UndoStack::new();
    checked_for(
        &mut state,
        &mut undo,
        0,
        &A::InitiatePvp {
            target_player_id: PlayerId::from(TEST_PVP_PLAYER_1_ID),
        },
    );
    checked_for(
        &mut state,
        &mut undo,
        1,
        &A::ChoosePvpAttendance {
            attendance: PvpDefenderAttendance::Full,
        },
    );
    // Defender (player 1) passes RangedSiege -> aggressor (player 0) attacks with powered Swiftness.
    checked_for(&mut state, &mut undo, 1, &A::EndCombatPhase);
    state.players[0].hand = vec![CardId::from(CARD_SWIFTNESS)];
    push_token(&mut state, 0, ManaColor::White);
    let play_swift = legal_actions_for(&state, &undo, 0)
        .into_iter()
        .find(|a| matches!(a, A::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_SWIFTNESS))
        .expect("aggressor can play powered Swiftness in PvP RangedSiege");
    checked_for(&mut state, &mut undo, 0, &play_swift);
    checked_for(&mut state, &mut undo, 0, &A::ResolveAttack);

    // Now defender (player 1, Braevalar) is in PvP Block sub-phase with state.combat == None.
    assert!(state.combat.is_none());
    assert!(state.pvp_combat.is_some());
    push_token(&mut state, 1, ManaColor::Green);
    state.players[1].hand = vec![
        CardId::from(CARD_CONCENTRATION),
        CardId::from(CARD_BRAEVALAR_ONE_WITH_THE_LAND),
        CardId::from(CARD_DETERMINATION),
        CardId::from(CARD_WOUND),
    ];

    let play_conc = legal_actions_for(&state, &undo, 1)
        .into_iter()
        .find(|a| matches!(a, A::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_CONCENTRATION))
        .expect("defender can play Concentration powered in PvP Block");
    checked_for(&mut state, &mut undo, 1, &play_conc);

    let p1_choices: Vec<usize> = legal_actions_for(&state, &undo, 1)
        .into_iter()
        .filter_map(|a| match a {
            A::ResolveChoice { choice_index } => Some(choice_index),
            _ => None,
        })
        .collect();
    assert_eq!(
        p1_choices,
        vec![0, 1],
        "PvP Block BoostTarget must offer both One With the Land (0) and Determination (1)"
    );

    checked_for(
        &mut state,
        &mut undo,
        1,
        &A::ResolveChoice { choice_index: 0 },
    );
    assert!(state.players[1].pending.active.is_none());
    assert_eq!(state.players[1].combat_accumulator.block, 4);
    assert_eq!(state.players[1].combat_accumulator.block_elements.fire, 4);
    assert_eq!(
        state.players[1]
            .hand
            .iter()
            .filter(|c| c.as_str() == CARD_WOUND)
            .count(),
        1
    );
}
