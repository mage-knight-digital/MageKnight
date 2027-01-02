use mk_data::cards::{
    CARD_CONCENTRATION, CARD_DETERMINATION, CARD_FROST_BRIDGE, CARD_GOLDYX_WILL_FOCUS, CARD_MARCH,
    CARD_MAXIMAL_EFFECT, CARD_POWER_OF_CRYSTALS, CARD_RAGE, CARD_SONG_OF_WIND,
    CARD_WOLFHAWK_TIRELESSNESS,
};
use mk_data::enemies::ENEMY_DIGGERS;
use mk_data::enemy_piles::format_enemy_token_id;
use mk_data::scenarios::{first_reconnaissance, SCENARIO_FIRST_RECONNAISSANCE};
use mk_data::skills::SKILL_TOVAK_MANA_OVERLOAD;
use mk_data::tactics::TACTIC_GREAT_START;
use mk_engine::{
    action_pipeline::apply_checked_action,
    combat::{execute_enter_combat, EnterCombatOptions},
    legal_actions::enumerate_legal_actions_with_undo,
    setup::{create_solo_game, create_solo_game_with_scenario, place_initial_tiles},
    undo::UndoStack,
};
use mk_types::{
    effect::CardEffect,
    enums::{CombatPhase, Hero, ManaColor, RoundPhase, Terrain},
    ids::{CardId, EnemyTokenId, SkillId},
    legal_action::LegalAction as A,
    modifier::{ModifierDuration, ModifierEffect, ModifierScope, TerrainOrAll},
    pending::{ActivePending, ChoiceResolution},
    scoring::ExpansionId,
    state::{GameState, ManaToken, ManaTokenSource},
};

fn checked(state: &mut GameState, undo: &mut UndoStack, action: &A) {
    let epoch = state.action_epoch;
    apply_checked_action(state, undo, 0, action, epoch)
        .unwrap_or_else(|err| panic!("checked action {action:?} failed: {err:?}"));
}

fn legal_actions(state: &GameState, undo: &UndoStack) -> Vec<A> {
    enumerate_legal_actions_with_undo(state, 0, undo).actions
}

fn find_checked(state: &GameState, undo: &UndoStack, pred: impl Fn(&A) -> bool) -> A {
    let all = legal_actions(state, undo);
    all.iter()
        .find(|a| pred(a))
        .cloned()
        .unwrap_or_else(|| panic!("expected matching legal action; available: {all:?}"))
}

fn push_token(state: &mut GameState, color: ManaColor) {
    state.players[0].pure_mana.push(ManaToken {
        color,
        source: ManaTokenSource::Effect,
        cannot_power_spells: false,
    });
}

fn setup_solo_turn(seed: u32, hero: Hero) -> (GameState, UndoStack) {
    let mut cfg = first_reconnaissance();
    cfg.enabled_expansions = vec![ExpansionId::LostLegion, ExpansionId::ShadesOfTezla];
    let mut state =
        create_solo_game_with_scenario(seed, hero, cfg, SCENARIO_FIRST_RECONNAISSANCE);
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

fn setup_solo_combat_attack_after_clean_block(seed: u32, hero: Hero) -> (GameState, UndoStack) {
    let (mut state, mut undo) = setup_solo_turn(seed, hero);
    let token = EnemyTokenId::from(format_enemy_token_id(ENEMY_DIGGERS, 1));
    execute_enter_combat(
        &mut state,
        0,
        &[token],
        false,
        None,
        EnterCombatOptions::default(),
    )
    .expect("enter combat");
    advance_combat_to_phase(&mut state, &mut undo, CombatPhase::Block);
    state.source.dice.clear();
    state.players[0].pure_mana.clear();
    push_token(&mut state, ManaColor::Blue);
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

fn assert_song_of_wind_powered_terrain_mods(state: &GameState, expect_lake: bool) {
    for terrain in [Terrain::Plains, Terrain::Desert, Terrain::Wasteland] {
        let has_mod = state.active_modifiers.iter().any(|m| {
            matches!(m.duration, ModifierDuration::Turn)
                && matches!(m.scope, ModifierScope::SelfScope)
                && matches!(
                    &m.effect,
                    ModifierEffect::TerrainCost {
                        terrain: TerrainOrAll::Specific(t),
                        amount: -2,
                        minimum: 0,
                        replace_cost: None,
                        coordinate: None,
                    } if *t == terrain
                )
        });
        assert!(
            has_mod,
            "missing Song of Wind -2 terrain modifier for {terrain:?}; active: {:?}",
            state.active_modifiers
        );
    }

    let has_lake = state.active_modifiers.iter().any(|m| {
        matches!(m.duration, ModifierDuration::Turn)
            && matches!(m.scope, ModifierScope::SelfScope)
            && matches!(
                &m.effect,
                ModifierEffect::TerrainCost {
                    terrain: TerrainOrAll::Specific(Terrain::Lake),
                    replace_cost: Some(0),
                    ..
                }
            )
    });
    assert_eq!(
        has_lake, expect_lake,
        "unexpected Lake cost 0 modifier state (expected {expect_lake}); active: {:?}",
        state.active_modifiers
    );
}

#[test]
fn concentration_boosts_song_of_wind_powered_move_by_2() {
    let (mut state, mut undo) = setup_solo_turn(310, Hero::Arythea);
    state.source.dice.clear();
    state.players[0].pure_mana.clear();
    push_token(&mut state, ManaColor::Green);
    state.players[0].hand = vec![
        CardId::from(CARD_CONCENTRATION),
        CardId::from(CARD_SONG_OF_WIND),
    ];

    let play_conc = find_checked(&state, &undo, |a| {
        matches!(a, A::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_CONCENTRATION)
    });
    checked(&mut state, &mut undo, &play_conc);

    assert!(state.players[0].pending.active.is_none());
    assert_eq!(
        state.players[0].move_points, 4,
        "Concentration (+2) boosting Song of Wind powered (Move 2) must grant Move 4"
    );
    assert_song_of_wind_powered_terrain_mods(&state, false);
}

#[test]
fn will_focus_boosts_song_of_wind_powered_move_by_3() {
    let (mut state, mut undo) = setup_solo_turn(311, Hero::Goldyx);
    state.source.dice.clear();
    state.players[0].pure_mana.clear();
    push_token(&mut state, ManaColor::Green);
    state.players[0].hand = vec![
        CardId::from(CARD_GOLDYX_WILL_FOCUS),
        CardId::from(CARD_SONG_OF_WIND),
    ];

    let play_wf = find_checked(&state, &undo, |a| {
        matches!(a, A::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_GOLDYX_WILL_FOCUS)
    });
    checked(&mut state, &mut undo, &play_wf);

    assert!(state.players[0].pending.active.is_none());
    assert_eq!(
        state.players[0].move_points, 5,
        "Will Focus (+3) boosting Song of Wind powered (Move 2) must grant Move 5"
    );
    assert_song_of_wind_powered_terrain_mods(&state, false);
}

#[test]
fn multi_target_boost_target_choice_preserves_move_boost_and_description() {
    for (seed, hero, booster_card, expected_boost, expected_move, expected_desc) in [
        (
            312,
            Hero::Arythea,
            CARD_CONCENTRATION,
            2,
            4,
            "Move 4, terrain reductions",
        ),
        (
            313,
            Hero::Goldyx,
            CARD_GOLDYX_WILL_FOCUS,
            3,
            5,
            "Move 5, terrain reductions",
        ),
    ] {
        let (mut state, mut undo) = setup_solo_turn(seed, hero);
        state.source.dice.clear();
        state.players[0].pure_mana.clear();
        push_token(&mut state, ManaColor::Green);
        state.players[0].hand = vec![
            CardId::from(booster_card),
            CardId::from(CARD_MARCH),
            CardId::from(CARD_SONG_OF_WIND),
        ];

        let play_booster = find_checked(&state, &undo, |a| {
            matches!(a, A::PlayCardPowered { card_id, .. } if card_id.as_str() == booster_card)
        });
        checked(&mut state, &mut undo, &play_booster);

        let sow_choice_idx = match &state.players[0].pending.active {
            Some(ActivePending::Choice(pc)) => match &pc.resolution {
                ChoiceResolution::BoostTarget {
                    eligible_hand_indices,
                } => {
                    let pos = eligible_hand_indices
                        .iter()
                        .position(|&hi| state.players[0].hand[hi].as_str() == CARD_SONG_OF_WIND)
                        .expect("Song of Wind must be in BoostTarget options");
                    assert!(
                        matches!(
                            pc.options[pos],
                            CardEffect::SongOfWindPowered { move_boost } if move_boost == expected_boost
                        ),
                        "expected boosted SongOfWindPowered {{ move_boost: {expected_boost} }}, got {:?}",
                        pc.options[pos]
                    );
                    assert_eq!(pc.options[pos].describe().as_deref(), Some(expected_desc));
                    pos
                }
                other => panic!("expected BoostTarget pending choice, got {other:?}"),
            },
            other => panic!("expected active choice pending, got {other:?}"),
        };

        checked(
            &mut state,
            &mut undo,
            &A::ResolveChoice {
                choice_index: sow_choice_idx,
            },
        );

        assert!(state.players[0].pending.active.is_none());
        assert_eq!(state.players[0].move_points, expected_move);
        assert_song_of_wind_powered_terrain_mods(&state, false);
    }
}

#[test]
fn boosted_song_of_wind_lake_choice_accept_decline_and_undo() {
    // 1. Decline Lake payment: keeps Blue token, no Lake modifier, Move stays 4.
    {
        let (mut state, mut undo) = setup_solo_turn(314, Hero::Arythea);
        state.source.dice.clear();
        state.players[0].pure_mana.clear();
        push_token(&mut state, ManaColor::Green);
        push_token(&mut state, ManaColor::Blue);
        state.players[0].hand = vec![
            CardId::from(CARD_CONCENTRATION),
            CardId::from(CARD_SONG_OF_WIND),
        ];

        let play_conc = find_checked(&state, &undo, |a| {
            matches!(a, A::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_CONCENTRATION)
        });
        checked(&mut state, &mut undo, &play_conc);

        assert!(
            matches!(
                state.players[0].pending.active,
                Some(ActivePending::Choice(ref pc))
                    if matches!(pc.resolution, ChoiceResolution::SongOfWindLake)
            ),
            "expected SongOfWindLake pending, got {:?}, move_points={}, center={:?}, pure_mana={:?}",
            state.players[0].pending.active,
            state.players[0].move_points,
            state.interactive_skill_center,
            state.players[0].pure_mana
        );
        assert_eq!(state.players[0].move_points, 4);
        assert_song_of_wind_powered_terrain_mods(&state, false);

        checked(&mut state, &mut undo, &A::ResolveChoice { choice_index: 0 });
        assert!(state.players[0].pending.active.is_none());
        assert_eq!(state.players[0].move_points, 4);
        assert_eq!(state.players[0].pure_mana.len(), 1);
        assert_eq!(state.players[0].pure_mana[0].color, ManaColor::Blue);
        assert_song_of_wind_powered_terrain_mods(&state, false);
    }

    // 2. Accept Lake payment + Undo: consumes Blue token, adds Lake cost 0, Move stays 5 (Will Focus),
    // and Undo restores Blue token, removes Lake cost 0, and re-opens SongOfWindLake with Move 5.
    {
        let (mut state, mut undo) = setup_solo_turn(315, Hero::Goldyx);
        state.source.dice.clear();
        state.players[0].pure_mana.clear();
        push_token(&mut state, ManaColor::Green);
        push_token(&mut state, ManaColor::Blue);
        state.players[0].hand = vec![
            CardId::from(CARD_GOLDYX_WILL_FOCUS),
            CardId::from(CARD_SONG_OF_WIND),
        ];

        let play_wf = find_checked(&state, &undo, |a| {
            matches!(a, A::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_GOLDYX_WILL_FOCUS)
        });
        checked(&mut state, &mut undo, &play_wf);

        assert!(
            matches!(
                state.players[0].pending.active,
                Some(ActivePending::Choice(ref pc))
                    if matches!(pc.resolution, ChoiceResolution::SongOfWindLake)
            ),
            "expected SongOfWindLake pending, got {:?}, move_points={}, center={:?}, pure_mana={:?}",
            state.players[0].pending.active,
            state.players[0].move_points,
            state.interactive_skill_center,
            state.players[0].pure_mana
        );
        assert_eq!(state.players[0].move_points, 5);

        checked(&mut state, &mut undo, &A::ResolveChoice { choice_index: 1 });
        assert!(state.players[0].pending.active.is_none());
        assert_eq!(state.players[0].move_points, 5);
        assert!(state.players[0].pure_mana.is_empty());
        assert_song_of_wind_powered_terrain_mods(&state, true);

        checked(&mut state, &mut undo, &A::Undo);
        assert!(
            matches!(
                state.players[0].pending.active,
                Some(ActivePending::Choice(ref pc))
                    if matches!(pc.resolution, ChoiceResolution::SongOfWindLake)
            ),
            "expected SongOfWindLake pending, got {:?}, move_points={}, center={:?}, pure_mana={:?}",
            state.players[0].pending.active,
            state.players[0].move_points,
            state.interactive_skill_center,
            state.players[0].pure_mana
        );
        assert_eq!(state.players[0].move_points, 5);
        assert_eq!(state.players[0].pure_mana.len(), 1);
        assert_eq!(state.players[0].pure_mana[0].color, ManaColor::Blue);
        assert_song_of_wind_powered_terrain_mods(&state, false);
    }
}

#[test]
fn boosted_song_of_wind_stacks_with_tirelessness_once_and_with_mana_overload() {
    // 1. Wolfhawk Tirelessness Powered (+1 Move per Move card) + Concentration (+2) + Song of Wind (2)
    // with Blue mana Lake accept -> Move = 4 (Tirelessness) + (2 + 2 + 1) = 9, with +1 applied once.
    {
        let (mut state, mut undo) = setup_solo_turn(316, Hero::Wolfhawk);
        state.source.dice.clear();
        state.players[0].pure_mana.clear();
        push_token(&mut state, ManaColor::Blue);
        push_token(&mut state, ManaColor::Green);
        push_token(&mut state, ManaColor::Blue);
        state.players[0].hand = vec![
            CardId::from(CARD_WOLFHAWK_TIRELESSNESS),
            CardId::from(CARD_CONCENTRATION),
            CardId::from(CARD_SONG_OF_WIND),
        ];

        let play_tirelessness = find_checked(&state, &undo, |a| {
            matches!(a, A::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_WOLFHAWK_TIRELESSNESS)
        });
        checked(&mut state, &mut undo, &play_tirelessness);
        assert_eq!(state.players[0].move_points, 4);

        let play_conc = find_checked(&state, &undo, |a| {
            matches!(a, A::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_CONCENTRATION)
        });
        checked(&mut state, &mut undo, &play_conc);
        assert_eq!(state.players[0].move_points, 9);
        assert!(
            matches!(
                state.players[0].pending.active,
                Some(ActivePending::Choice(ref pc))
                    if matches!(pc.resolution, ChoiceResolution::SongOfWindLake)
            ),
            "expected SongOfWindLake pending, got {:?}, move_points={}, center={:?}, pure_mana={:?}",
            state.players[0].pending.active,
            state.players[0].move_points,
            state.interactive_skill_center,
            state.players[0].pure_mana
        );

        checked(&mut state, &mut undo, &A::ResolveChoice { choice_index: 1 });
        assert!(state.players[0].pending.active.is_none());
        assert_eq!(state.players[0].move_points, 9);
        assert_song_of_wind_powered_terrain_mods(&state, true);
    }

    // 2. Tovak Mana Overload (Green) + Concentration (+2) + Song of Wind (2) with Blue mana Lake accept
    // -> Move = 2 + 2 + 4 (Mana Overload) = 8 + Lake cost 0.
    {
        let mut state = create_solo_game(317, Hero::Tovak);
        state.round_phase = RoundPhase::PlayerTurns;
        state.source.dice.clear();
        state.players[0]
            .skills
            .push(SkillId::from(SKILL_TOVAK_MANA_OVERLOAD));
        state.players[0].hand = vec![CardId::from(CARD_MARCH)];
        state.players[0].deck = vec![CardId::from(CARD_MARCH); 6];
        let mut undo = UndoStack::new();

        checked(
            &mut state,
            &mut undo,
            &A::UseSkill {
                skill_id: SkillId::from(SKILL_TOVAK_MANA_OVERLOAD),
            },
        );
        // Color order in Mana Overload choice: 0=Red, 1=Blue, 2=Green, 3=White.
        checked(&mut state, &mut undo, &A::ResolveChoice { choice_index: 2 });
        checked(
            &mut state,
            &mut undo,
            &A::PlayCardBasic {
                hand_index: 0,
                card_id: CardId::from(CARD_MARCH),
            },
        );
        checked(&mut state, &mut undo, &A::EndTurn);

        state.source.dice.clear();
        state.players[0].crystals = Default::default();
        state.players[0].pure_mana.clear();
        push_token(&mut state, ManaColor::Green);
        push_token(&mut state, ManaColor::Blue);
        state.players[0].hand = vec![
            CardId::from(CARD_CONCENTRATION),
            CardId::from(CARD_SONG_OF_WIND),
        ];

        let play_conc = find_checked(&state, &undo, |a| {
            matches!(a, A::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_CONCENTRATION)
        });
        checked(&mut state, &mut undo, &play_conc);
        assert!(
            matches!(
                state.players[0].pending.active,
                Some(ActivePending::Choice(ref pc))
                    if matches!(pc.resolution, ChoiceResolution::SongOfWindLake)
            ),
            "expected SongOfWindLake pending, got {:?}, move_points={}, center={:?}, pure_mana={:?}",
            state.players[0].pending.active,
            state.players[0].move_points,
            state.interactive_skill_center,
            state.players[0].pure_mana
        );
        assert_eq!(state.players[0].move_points, 4);

        checked(&mut state, &mut undo, &A::ResolveChoice { choice_index: 1 });
        assert!(state.players[0].pending.active.is_none());
        assert!(state.players[0].pending.mana_overload.is_none());
        assert_eq!(
            state.players[0].move_points, 8,
            "Mana Overload (+4) + Concentration (+2) + Song of Wind powered (2) must grant Move 8"
        );
        assert_song_of_wind_powered_terrain_mods(&state, true);
    }
}

#[test]
fn control_unboosted_song_of_wind_powered_still_grants_move_2_and_terrain_and_lake() {
    let (mut state, mut undo) = setup_solo_turn(318, Hero::Arythea);
    state.source.dice.clear();
    state.players[0].pure_mana.clear();
    push_token(&mut state, ManaColor::White);
    push_token(&mut state, ManaColor::Blue);
    state.players[0].hand = vec![CardId::from(CARD_SONG_OF_WIND)];

    let play_sow = find_checked(&state, &undo, |a| {
        matches!(a, A::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_SONG_OF_WIND)
    });
    checked(&mut state, &mut undo, &play_sow);

    assert_eq!(state.players[0].move_points, 2);
    assert!(matches!(
        state.players[0].pending.active,
        Some(ActivePending::Choice(ref pc))
            if matches!(pc.resolution, ChoiceResolution::SongOfWindLake)
    ));
    assert_song_of_wind_powered_terrain_mods(&state, false);

    checked(&mut state, &mut undo, &A::ResolveChoice { choice_index: 1 });
    assert!(state.players[0].pending.active.is_none());
    assert_eq!(state.players[0].move_points, 2);
    assert!(state.players[0].pure_mana.is_empty());
    assert_song_of_wind_powered_terrain_mods(&state, true);
}

#[test]
fn control_maximal_effect_powered_song_of_wind_stays_unboosted() {
    let (mut state, mut undo) = setup_solo_turn(319, Hero::Arythea);
    state.source.dice.clear();
    state.players[0].pure_mana.clear();
    push_token(&mut state, ManaColor::Red);
    state.players[0].hand = vec![
        CardId::from(CARD_MAXIMAL_EFFECT),
        CardId::from(CARD_SONG_OF_WIND),
    ];

    let play_me = find_checked(&state, &undo, |a| {
        matches!(a, A::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_MAXIMAL_EFFECT)
    });
    checked(&mut state, &mut undo, &play_me);
    checked(
        &mut state,
        &mut undo,
        &A::ResolveMaximalEffect { hand_index: 0 },
    );

    assert!(state.players[0].pending.active.is_none());
    assert_eq!(
        state.players[0].move_points, 4,
        "Maximal Effect powered executing Song of Wind powered twice without CardBoost must grant Move 4"
    );
    assert_song_of_wind_powered_terrain_mods(&state, false);
}

#[test]
fn control_concentration_boosts_frost_bridge_power_of_crystals_and_rage() {
    // 1. Frost Bridge powered (Move 4 + lake/swamp cost 1) + Concentration (+2) = Move 6.
    {
        let (mut state, mut undo) = setup_solo_turn(310, Hero::Arythea);
        state.source.dice.clear();
        state.players[0].pure_mana.clear();
        push_token(&mut state, ManaColor::Green);
        state.players[0].hand = vec![
            CardId::from(CARD_CONCENTRATION),
            CardId::from(CARD_FROST_BRIDGE),
        ];
        let play_conc = find_checked(&state, &undo, |a| {
            matches!(a, A::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_CONCENTRATION)
        });
        checked(&mut state, &mut undo, &play_conc);
        assert_eq!(state.players[0].move_points, 6);
    }

    // 2. Power of Crystals powered (Move 4 choice) + Concentration (+2) = Move 6.
    {
        let (mut state, mut undo) = setup_solo_turn(310, Hero::Arythea);
        state.source.dice.clear();
        state.players[0].pure_mana.clear();
        push_token(&mut state, ManaColor::Green);
        state.players[0].hand = vec![
            CardId::from(CARD_CONCENTRATION),
            CardId::from(CARD_POWER_OF_CRYSTALS),
        ];
        let play_conc = find_checked(&state, &undo, |a| {
            matches!(a, A::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_CONCENTRATION)
        });
        checked(&mut state, &mut undo, &play_conc);
        checked(&mut state, &mut undo, &A::ResolveChoice { choice_index: 0 });
        assert_eq!(state.players[0].move_points, 6);
    }

    // 3. Rage powered (Attack 4) + Concentration (+2) in Attack phase = Attack 6.
    {
        let (mut state, mut undo) = setup_solo_combat_attack_after_clean_block(312, Hero::Arythea);
        state.source.dice.clear();
        state.players[0].pure_mana.clear();
        push_token(&mut state, ManaColor::Green);
        state.players[0].hand = vec![CardId::from(CARD_CONCENTRATION), CardId::from(CARD_RAGE)];
        let play_conc = find_checked(&state, &undo, |a| {
            matches!(a, A::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_CONCENTRATION)
        });
        checked(&mut state, &mut undo, &play_conc);
        assert_eq!(state.players[0].combat_accumulator.attack.normal, 6);
    }
}
