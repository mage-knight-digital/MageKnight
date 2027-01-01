//! Integration tests for Krang's Savage Harvesting (`CARD_KRANG_SAVAGE_HARVESTING`, #1786).
//!
//! Covers:
//! - Basic: "Once this turn" (skip preserves charge, discard consumes charge, next move has no prompt)
//! - Powered: "Each time this turn" (multiple discards including colored Ring Artifact 4-color choice)
//! - Empty / Wound-only hand: no prompt and Basic charge preserved
//! - `ChallengeRampagingSelection` collision: defers via `DeferredPending::SavageHarvesting` and promotes
//!   after challenge confirmation without clobbering combat entry
//! - Direct assault / provocation combat entry: prompts cleanly before combat actions
//! - Reveal undo safety: `undo_stack.set_checkpoint()` runs before Savage Harvesting prompt
//! - Basic + Powered stacked: Powered covers remaining moves after discarding

use mk_data::{
    cards::{CARD_KRANG_SAVAGE_HARVESTING, CARD_MARCH, CARD_RAGE, CARD_RUBY_RING, CARD_WOUND},
    enemies::{ENEMY_DIGGERS, ENEMY_PROWLERS},
    enemy_piles::format_enemy_token_id,
    scenarios::{full_conquest_2p, solo_conquest, SCENARIO_FULL_CONQUEST_2P, SCENARIO_SOLO_CONQUEST},
    tactics::TACTIC_SPARING_POWER,
};
use mk_engine::{
    action_pipeline::apply_checked_action,
    legal_actions::enumerate_legal_actions_with_undo,
    setup::{create_multiplayer_game, create_solo_game_with_scenario, place_initial_tiles},
    undo::UndoStack,
};
use mk_types::{
    enums::{
        BasicManaColor, EnemyColor, Hero, PvpDefenderAttendance, RampagingEnemyType, RoundPhase,
        SiteType, Terrain, TileId,
    },
    hex::HexCoord,
    ids::{CardId, EnemyTokenId, RuinsTokenId, TacticId},
    legal_action::LegalAction,
    modifier::ModifierEffect,
    pending::{ActivePending, ChoiceResolution, DeferredPending, PendingTacticDecision},
    state::{GameState, HexEnemy, HexState, PlayerFlags, RuinsToken, Site},
};

fn base_krang_state(hand: &[&str]) -> (GameState, UndoStack) {
    let mut state =
        create_solo_game_with_scenario(42, Hero::Krang, solo_conquest(), SCENARIO_SOLO_CONQUEST);
    state.round_phase = RoundPhase::PlayerTurns;
    let origin = HexCoord::new(0, 0);
    state.players[0].position = Some(origin);
    state.players[0].hand = hand.iter().map(|id| CardId::from(*id)).collect();
    state.players[0].deck.clear();
    state.players[0].discard.clear();
    state.players[0].flags.remove(PlayerFlags::HAS_TAKEN_ACTION_THIS_TURN);
    state.players[0].flags.remove(PlayerFlags::HAS_COMBATTED_THIS_TURN);
    state.players[0].flags.remove(PlayerFlags::DISCARDED_CARD_THIS_TURN);
    state.players[0].move_points = 0;
    state.players[0].reputation = 0;
    state.players[0].crystals = Default::default();
    state.source.dice.clear();
    state.combat = None;

    for coord in [
        origin,
        HexCoord::new(1, 0),
        HexCoord::new(2, 0),
        HexCoord::new(3, 0),
        HexCoord::new(1, -1),
        HexCoord::new(0, -1),
        HexCoord::new(-1, 0),
        HexCoord::new(2, -1),
        HexCoord::new(1, 1),
    ] {
        set_plains(&mut state, coord);
    }

    (state, UndoStack::new())
}

fn set_plains(state: &mut GameState, coord: HexCoord) {
    state.map.hexes.insert(
        coord.key(),
        HexState {
            coord,
            terrain: Terrain::Plains,
            tile_id: TileId::StartingA,
            site: None,
            rampaging_enemies: Default::default(),
            enemies: Default::default(),
            ruins_token: None,
            shield_tokens: Vec::new(),
        },
    );
}

fn place_rampaging(
    state: &mut GameState,
    coord: HexCoord,
    rampaging_type: RampagingEnemyType,
    enemy_id: &str,
    copy: u32,
    color: EnemyColor,
) {
    let hex = state.map.hexes.get_mut(&coord.key()).expect("hex exists");
    hex.rampaging_enemies.push(rampaging_type);
    hex.enemies.push(HexEnemy {
        token_id: EnemyTokenId::from(format_enemy_token_id(enemy_id, copy)),
        color,
        is_revealed: true,
    });
}

fn apply_action(state: &mut GameState, undo: &mut UndoStack, action: LegalAction) {
    let legal = enumerate_legal_actions_with_undo(state, 0, undo);
    assert!(
        legal.actions.contains(&action),
        "expected {action:?} in legal actions: {:?}",
        legal.actions
    );
    apply_checked_action(state, undo, 0, &action, legal.epoch).unwrap();
}

fn find_savage_harvesting_choice(state: &GameState) -> (&[CardId], bool, bool) {
    match &state.players[0].pending.active {
        Some(ActivePending::Choice(choice)) => match &choice.resolution {
            ChoiceResolution::DiscardForCrystalSelect {
                eligible_card_ids,
                optional,
                consume_savage_harvesting,
            } => (
                eligible_card_ids.as_slice(),
                *optional,
                *consume_savage_harvesting,
            ),
            other => panic!("expected DiscardForCrystalSelect, got {other:?}"),
        },
        other => panic!("expected ActivePending::Choice, got {other:?}"),
    }
}

#[test]
fn savage_harvesting_basic_skip_preserves_charge_then_discards_once() {
    let (mut state, mut undo) =
        base_krang_state(&[CARD_KRANG_SAVAGE_HARVESTING, CARD_RAGE, CARD_MARCH]);
    // Give extra move points so we can step 3 hexes in one turn (Basic grants Move 2).
    state.players[0].move_points = 4;

    apply_action(
        &mut state,
        &mut undo,
        LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_KRANG_SAVAGE_HARVESTING),
        },
    );
    assert_eq!(state.players[0].move_points, 6);
    assert_eq!(state.players[0].reputation, 0);
    assert!(state.active_modifiers.iter().any(|m| matches!(
        m.effect,
        ModifierEffect::SavageHarvesting {
            remaining: Some(1)
        }
    )));

    // Move hex 1 -> prompted; Skip preserves Basic charge.
    apply_action(&mut state, &mut undo, LegalAction::Move { target: HexCoord::new(1, 0), cost: 2 });
    let (eligible, optional, consume) = find_savage_harvesting_choice(&state);
    assert!(optional);
    assert!(consume);
    assert_eq!(eligible, &[CardId::from(CARD_RAGE), CardId::from(CARD_MARCH)]);
    apply_action(&mut state, &mut undo, LegalAction::ResolveChoice { choice_index: 0 });
    assert_eq!(state.players[0].crystals.red, 0);
    assert!(!state.players[0].flags.contains(PlayerFlags::DISCARDED_CARD_THIS_TURN));
    assert!(state.active_modifiers.iter().any(|m| matches!(
        m.effect,
        ModifierEffect::SavageHarvesting {
            remaining: Some(1)
        }
    )));

    // Move hex 2 -> prompted again; discard CARD_RAGE -> Red crystal & charge consumed.
    apply_action(&mut state, &mut undo, LegalAction::Move { target: HexCoord::new(2, 0), cost: 2 });
    apply_action(&mut state, &mut undo, LegalAction::ResolveChoice { choice_index: 1 });
    assert_eq!(state.players[0].crystals.red, 1);
    assert!(state.players[0].flags.contains(PlayerFlags::DISCARDED_CARD_THIS_TURN));
    assert!(!state
        .active_modifiers
        .iter()
        .any(|m| matches!(m.effect, ModifierEffect::SavageHarvesting { .. })));

    // Move hex 3 -> no prompt.
    apply_action(&mut state, &mut undo, LegalAction::Move { target: HexCoord::new(3, 0), cost: 2 });
    assert!(state.players[0].pending.active.is_none());
}

#[test]
fn savage_harvesting_powered_triggers_each_move_and_ring_artifact_offers_four_colors() {
    let (mut state, mut undo) =
        base_krang_state(&[CARD_KRANG_SAVAGE_HARVESTING, CARD_MARCH, CARD_RUBY_RING]);
    state.players[0].crystals.green = 1;

    apply_action(
        &mut state,
        &mut undo,
        LegalAction::PlayCardPowered {
            hand_index: 0,
            card_id: CardId::from(CARD_KRANG_SAVAGE_HARVESTING),
            mana_color: Some(BasicManaColor::Green),
        },
    );
    assert_eq!(state.players[0].move_points, 4);
    assert_eq!(state.players[0].reputation, 0);
    assert_eq!(state.players[0].crystals.green, 0);
    assert!(state.active_modifiers.iter().any(|m| matches!(
        m.effect,
        ModifierEffect::SavageHarvesting { remaining: None }
    )));

    // Move hex 1 -> discard CARD_MARCH -> gains Green crystal.
    apply_action(&mut state, &mut undo, LegalAction::Move { target: HexCoord::new(1, 0), cost: 2 });
    let (_, optional, consume) = find_savage_harvesting_choice(&state);
    assert!(optional);
    assert!(!consume);
    apply_action(&mut state, &mut undo, LegalAction::ResolveChoice { choice_index: 1 });
    assert_eq!(state.players[0].crystals.green, 1);
    assert!(state.players[0].pending.active.is_none());

    // Move hex 2 -> discard CARD_RUBY_RING -> 4-color crystal choice -> pick Blue (index 1).
    apply_action(&mut state, &mut undo, LegalAction::Move { target: HexCoord::new(2, 0), cost: 2 });
    let (eligible, optional, consume) = find_savage_harvesting_choice(&state);
    assert!(optional);
    assert!(!consume);
    assert_eq!(eligible, &[CardId::from(CARD_RUBY_RING)]);

    apply_action(&mut state, &mut undo, LegalAction::ResolveChoice { choice_index: 1 });
    assert_eq!(state.players[0].crystals.red, 0);
    match &state.players[0].pending.active {
        Some(ActivePending::Choice(choice)) => {
            assert_eq!(choice.options.len(), 4);
        }
        other => panic!("expected 4-color crystal choice after Ruby Ring discard, got {other:?}"),
    }
    apply_action(&mut state, &mut undo, LegalAction::ResolveChoice { choice_index: 1 });
    assert_eq!(state.players[0].crystals.blue, 1);
    assert_eq!(state.players[0].crystals.red, 0);
    assert!(state.players[0].pending.active.is_none());
    assert!(state.active_modifiers.iter().any(|m| matches!(
        m.effect,
        ModifierEffect::SavageHarvesting { remaining: None }
    )));
}

#[test]
fn savage_harvesting_wound_only_hand_does_not_prompt_or_consume_basic_charge() {
    let (mut state, mut undo) = base_krang_state(&[CARD_KRANG_SAVAGE_HARVESTING, CARD_WOUND]);
    state.players[0].move_points = 2;

    apply_action(
        &mut state,
        &mut undo,
        LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_KRANG_SAVAGE_HARVESTING),
        },
    );

    // Move hex 1 with only a Wound in hand -> no prompt, charge intact.
    apply_action(&mut state, &mut undo, LegalAction::Move { target: HexCoord::new(1, 0), cost: 2 });
    assert!(state.players[0].pending.active.is_none());
    assert!(state.active_modifiers.iter().any(|m| matches!(
        m.effect,
        ModifierEffect::SavageHarvesting {
            remaining: Some(1)
        }
    )));

    // Add a real card and move hex 2 -> prompt fires now.
    state.players[0].hand.push(CardId::from(CARD_RAGE));
    apply_action(&mut state, &mut undo, LegalAction::Move { target: HexCoord::new(2, 0), cost: 2 });
    let (eligible, _, consume) = find_savage_harvesting_choice(&state);
    assert!(consume);
    assert_eq!(eligible, &[CardId::from(CARD_RAGE)]);
}

#[test]
fn savage_harvesting_defers_behind_challenge_rampaging_selection_and_promotes_on_confirm() {
    let (mut state, mut undo) = base_krang_state(&[CARD_KRANG_SAVAGE_HARVESTING, CARD_RAGE]);
    // Moving from (0, 0) to (1, 0) provokes rampaging at (1, -1) (adjacent to both)
    // and has optional adjacent rampaging at (2, 0).
    place_rampaging(
        &mut state,
        HexCoord::new(1, -1),
        RampagingEnemyType::OrcMarauder,
        ENEMY_DIGGERS,
        1,
        EnemyColor::Green,
    );
    place_rampaging(
        &mut state,
        HexCoord::new(2, 0),
        RampagingEnemyType::OrcMarauder,
        ENEMY_PROWLERS,
        1,
        EnemyColor::Green,
    );

    apply_action(
        &mut state,
        &mut undo,
        LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_KRANG_SAVAGE_HARVESTING),
        },
    );

    apply_action(&mut state, &mut undo, LegalAction::Move { target: HexCoord::new(1, 0), cost: 2 });
    assert!(matches!(
        state.players[0].pending.active,
        Some(ActivePending::ChallengeRampagingSelection(_))
    ));
    assert!(state
        .players[0]
        .pending
        .deferred
        .iter()
        .any(|d| matches!(d, DeferredPending::SavageHarvesting)));

    // Confirm challenge -> combat starts and Savage Harvesting promotes cleanly.
    apply_action(&mut state, &mut undo, LegalAction::ConfirmRampagingChallenge);
    assert!(state.combat.is_some());
    assert!(!state
        .players[0]
        .pending
        .deferred
        .iter()
        .any(|d| matches!(d, DeferredPending::SavageHarvesting)));
    let (eligible, optional, consume) = find_savage_harvesting_choice(&state);
    assert!(optional);
    assert!(consume);
    assert_eq!(eligible, &[CardId::from(CARD_RAGE)]);

    // Legal actions expose ResolveChoice while combat.is_some().
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(legal.actions.contains(&LegalAction::ResolveChoice { choice_index: 1 }));
    apply_action(&mut state, &mut undo, LegalAction::ResolveChoice { choice_index: 1 });
    assert_eq!(state.players[0].crystals.red, 1);
    assert!(state.players[0].pending.active.is_none());
    assert!(state.combat.is_some());
}

#[test]
fn savage_harvesting_direct_provocation_prompts_before_combat_actions() {
    let (mut state, mut undo) = base_krang_state(&[CARD_KRANG_SAVAGE_HARVESTING, CARD_RAGE]);
    // Moving from (0, 0) to (1, 0) provokes rampaging at (1, -1) (adjacent to both)
    // with no optional adjacent rampaging.
    place_rampaging(
        &mut state,
        HexCoord::new(1, -1),
        RampagingEnemyType::OrcMarauder,
        ENEMY_DIGGERS,
        1,
        EnemyColor::Green,
    );

    apply_action(
        &mut state,
        &mut undo,
        LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_KRANG_SAVAGE_HARVESTING),
        },
    );

    apply_action(&mut state, &mut undo, LegalAction::Move { target: HexCoord::new(1, 0), cost: 2 });
    assert!(state.combat.is_some());
    let (eligible, optional, consume) = find_savage_harvesting_choice(&state);
    assert!(optional);
    assert!(consume);
    assert_eq!(eligible, &[CardId::from(CARD_RAGE)]);
    apply_action(&mut state, &mut undo, LegalAction::ResolveChoice { choice_index: 1 });
    assert_eq!(state.players[0].crystals.red, 1);
    assert!(state.players[0].pending.active.is_none());
}

#[test]
fn savage_harvesting_reveal_sets_undo_checkpoint_before_prompt() {
    let (mut state, mut undo) = base_krang_state(&[CARD_KRANG_SAVAGE_HARVESTING, CARD_RAGE]);
    state
        .map
        .hexes
        .get_mut(&HexCoord::new(1, 0).key())
        .unwrap()
        .ruins_token = Some(RuinsToken {
        token_id: RuinsTokenId::from("ruins_test_1"),
        is_revealed: false,
    });

    apply_action(
        &mut state,
        &mut undo,
        LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_KRANG_SAVAGE_HARVESTING),
        },
    );
    apply_action(&mut state, &mut undo, LegalAction::Move { target: HexCoord::new(1, 0), cost: 2 });
    assert!(state
        .map
        .hexes
        .get(&HexCoord::new(1, 0).key())
        .unwrap()
        .ruins_token
        .as_ref()
        .unwrap()
        .is_revealed);
    find_savage_harvesting_choice(&state);
    assert!(
        !undo.can_undo(),
        "undo checkpoint must be set after Ruins reveal before Savage Harvesting prompt"
    );
}

#[test]
fn savage_harvesting_basic_plus_powered_stacked_keeps_unlimited() {
    let (mut state, mut undo) = base_krang_state(&[
        CARD_KRANG_SAVAGE_HARVESTING,
        CARD_KRANG_SAVAGE_HARVESTING,
        CARD_RAGE,
        CARD_MARCH,
    ]);
    state.players[0].crystals.green = 1;

    // Play Basic first, then Powered.
    apply_action(
        &mut state,
        &mut undo,
        LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_KRANG_SAVAGE_HARVESTING),
        },
    );
    apply_action(
        &mut state,
        &mut undo,
        LegalAction::PlayCardPowered {
            hand_index: 0,
            card_id: CardId::from(CARD_KRANG_SAVAGE_HARVESTING),
            mana_color: Some(BasicManaColor::Green),
        },
    );

    // Move hex 1 -> discard CARD_RAGE -> consume flag is false (Powered covers turn).
    apply_action(&mut state, &mut undo, LegalAction::Move { target: HexCoord::new(1, 0), cost: 2 });
    let (_, _, consume) = find_savage_harvesting_choice(&state);
    assert!(!consume);
    apply_action(&mut state, &mut undo, LegalAction::ResolveChoice { choice_index: 1 });
    assert_eq!(state.players[0].crystals.red, 1);

    // Move hex 2 -> still prompted!
    apply_action(&mut state, &mut undo, LegalAction::Move { target: HexCoord::new(2, 0), cost: 2 });
    let (eligible, _, consume) = find_savage_harvesting_choice(&state);
    assert!(!consume);
    assert_eq!(eligible, &[CardId::from(CARD_MARCH)]);
}

fn find_savage_harvesting_choice_for(state: &GameState, player_idx: usize) -> (&[CardId], bool, bool) {
    match &state.players[player_idx].pending.active {
        Some(ActivePending::Choice(choice)) => match &choice.resolution {
            ChoiceResolution::DiscardForCrystalSelect {
                eligible_card_ids,
                optional,
                consume_savage_harvesting,
            } => (
                eligible_card_ids.as_slice(),
                *optional,
                *consume_savage_harvesting,
            ),
            other => panic!("expected DiscardForCrystalSelect, got {other:?}"),
        },
        other => panic!("expected active Choice pending for player {player_idx}, got {other:?}"),
    }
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
        "expected {action:?} in legal actions for player {player_idx}: {:?}",
        legal.actions
    );
    apply_checked_action(state, undo, player_idx, &action, legal.epoch).unwrap();
}

#[test]
fn savage_harvesting_triggers_when_moving_into_rival_owned_keep_both_player_orders() {
    for (aggressor_idx, defender_idx, defender_has_sparing_power) in [
        (0usize, 1usize, false),
        (1usize, 0usize, false),
        (0usize, 1usize, true),
        (1usize, 0usize, true),
    ] {
        let heroes = if aggressor_idx == 0 {
            [Hero::Krang, Hero::Tovak]
        } else {
            [Hero::Tovak, Hero::Krang]
        };
        let mut state = create_multiplayer_game(
            99,
            &heroes,
            full_conquest_2p(),
            SCENARIO_FULL_CONQUEST_2P,
        );
        place_initial_tiles(&mut state);
        state.round_phase = RoundPhase::PlayerTurns;
        for p in &mut state.players {
            p.pending = Default::default();
            p.crystals = Default::default();
            p.flags.remove(PlayerFlags::HAS_TAKEN_ACTION_THIS_TURN);
            p.flags.remove(PlayerFlags::HAS_COMBATTED_THIS_TURN);
            p.flags.remove(PlayerFlags::DISCARDED_CARD_THIS_TURN);
        }
        let aggressor_id = state.players[aggressor_idx].id.clone();
        let defender_id = state.players[defender_idx].id.clone();
        state.current_player_index = state
            .turn_order
            .iter()
            .position(|id| id == &aggressor_id)
            .unwrap() as u32;

        let start = HexCoord::new(0, 0);
        let keep_coord = HexCoord::new(1, 0);
        set_plains(&mut state, start);
        state.map.hexes.insert(
            keep_coord.key(),
            HexState {
                coord: keep_coord,
                terrain: Terrain::Plains,
                tile_id: TileId::StartingA,
                site: Some(Site {
                    site_type: SiteType::Keep,
                    owner: Some(defender_id.clone()),
                    is_conquered: true,
                    is_burned: false,
                    city_color: None,
                    mine_color: None,
                    deep_mine_colors: None,
                    is_secret: false,
                }),
                rampaging_enemies: Default::default(),
                enemies: Default::default(),
                ruins_token: None,
                shield_tokens: Vec::new(),
            },
        );
        state.players[aggressor_idx].position = Some(start);
        state.players[aggressor_idx].hand = vec![
            CardId::from(CARD_KRANG_SAVAGE_HARVESTING),
            CardId::from(CARD_RAGE),
        ];
        state.players[aggressor_idx].deck.clear();
        state.players[aggressor_idx].discard.clear();
        state.players[aggressor_idx].move_points = 0;

        state.players[defender_idx].position = Some(keep_coord);
        state.players[defender_idx].hand = vec![CardId::from(CARD_MARCH)];
        state.players[defender_idx].deck = vec![CardId::from(CARD_RAGE), CardId::from(CARD_MARCH)];
        if defender_has_sparing_power {
            state.players[defender_idx].selected_tactic = Some(TacticId::from(TACTIC_SPARING_POWER));
        }

        let mut undo = UndoStack::new();
        apply_action_for(
            &mut state,
            &mut undo,
            aggressor_idx,
            LegalAction::PlayCardBasic {
                hand_index: 0,
                card_id: CardId::from(CARD_KRANG_SAVAGE_HARVESTING),
            },
        );
        apply_action_for(
            &mut state,
            &mut undo,
            aggressor_idx,
            LegalAction::Move {
                target: keep_coord,
                cost: 2,
            },
        );

        assert!(
            state.pvp_combat.is_some(),
            "moving into rival-owned Keep must initiate PvP combat"
        );
        let (eligible, optional, consume) =
            find_savage_harvesting_choice_for(&state, aggressor_idx);
        assert!(optional);
        assert!(consume);
        assert_eq!(eligible, &[CardId::from(CARD_RAGE)]);

        if defender_has_sparing_power {
            assert!(matches!(
                state.players[defender_idx].pending.active,
                Some(ActivePending::TacticDecision(PendingTacticDecision::SparingPower))
            ));
        }

        // Aggressor must get the ResolveChoice actions (not defender!) while DiscardForCrystalSelect is active.
        let defender_legal_while_sh = enumerate_legal_actions_with_undo(&state, defender_idx, &undo);
        assert!(
            defender_legal_while_sh.actions.is_empty(),
            "defender must wait until aggressor resolves Savage Harvesting (aggressor={aggressor_idx}, sparing={defender_has_sparing_power})"
        );
        apply_action_for(
            &mut state,
            &mut undo,
            aggressor_idx,
            LegalAction::ResolveChoice { choice_index: 1 },
        );
        assert_eq!(state.players[aggressor_idx].crystals.red, 1);
        assert!(state.players[aggressor_idx].pending.active.is_none());

        // Defender then cleanly receives ChoosePvpAttendance with zero deadlock.
        let defender_legal = enumerate_legal_actions_with_undo(&state, defender_idx, &undo);
        assert!(
            defender_legal.actions.iter().any(|a| matches!(
                a,
                LegalAction::ChoosePvpAttendance {
                    attendance: PvpDefenderAttendance::Full | PvpDefenderAttendance::Partial
                }
            )),
            "defender must receive ChoosePvpAttendance after aggressor resolves Savage Harvesting (aggressor={aggressor_idx}, sparing={defender_has_sparing_power})"
        );
    }
}

#[test]
fn savage_harvesting_pvp_artifact_discard_keeps_control_through_crystal_color_choice() {
    for (aggressor_idx, defender_idx) in [(0usize, 1usize), (1usize, 0usize)] {
        let heroes = if aggressor_idx == 0 {
            [Hero::Krang, Hero::Tovak]
        } else {
            [Hero::Tovak, Hero::Krang]
        };
        let mut state = create_multiplayer_game(
            101,
            &heroes,
            full_conquest_2p(),
            SCENARIO_FULL_CONQUEST_2P,
        );
        place_initial_tiles(&mut state);
        state.round_phase = RoundPhase::PlayerTurns;
        for p in &mut state.players {
            p.pending = Default::default();
            p.crystals = Default::default();
            p.flags.remove(PlayerFlags::HAS_TAKEN_ACTION_THIS_TURN);
            p.flags.remove(PlayerFlags::HAS_COMBATTED_THIS_TURN);
            p.flags.remove(PlayerFlags::DISCARDED_CARD_THIS_TURN);
        }
        let aggressor_id = state.players[aggressor_idx].id.clone();
        let defender_id = state.players[defender_idx].id.clone();
        state.current_player_index = state
            .turn_order
            .iter()
            .position(|id| id == &aggressor_id)
            .unwrap() as u32;

        let start = HexCoord::new(0, 0);
        let keep_coord = HexCoord::new(1, 0);
        set_plains(&mut state, start);
        state.map.hexes.insert(
            keep_coord.key(),
            HexState {
                coord: keep_coord,
                terrain: Terrain::Plains,
                tile_id: TileId::StartingA,
                site: Some(Site {
                    site_type: SiteType::Keep,
                    owner: Some(defender_id),
                    is_conquered: true,
                    is_burned: false,
                    city_color: None,
                    mine_color: None,
                    deep_mine_colors: None,
                    is_secret: false,
                }),
                rampaging_enemies: Default::default(),
                enemies: Default::default(),
                ruins_token: None,
                shield_tokens: Vec::new(),
            },
        );
        state.players[aggressor_idx].position = Some(start);
        state.players[aggressor_idx].hand = vec![
            CardId::from(CARD_KRANG_SAVAGE_HARVESTING),
            CardId::from(CARD_RUBY_RING),
        ];
        state.players[aggressor_idx].deck.clear();
        state.players[aggressor_idx].discard.clear();
        state.players[aggressor_idx].move_points = 0;

        state.players[defender_idx].position = Some(keep_coord);
        state.players[defender_idx].hand = vec![CardId::from(CARD_MARCH)];
        state.players[defender_idx].deck = vec![CardId::from(CARD_RAGE), CardId::from(CARD_MARCH)];
        state.players[defender_idx].selected_tactic = Some(TacticId::from(TACTIC_SPARING_POWER));

        let mut undo = UndoStack::new();
        apply_action_for(
            &mut state,
            &mut undo,
            aggressor_idx,
            LegalAction::PlayCardBasic {
                hand_index: 0,
                card_id: CardId::from(CARD_KRANG_SAVAGE_HARVESTING),
            },
        );
        apply_action_for(
            &mut state,
            &mut undo,
            aggressor_idx,
            LegalAction::Move {
                target: keep_coord,
                cost: 2,
            },
        );
        assert!(state.pvp_combat.is_some());
        assert!(matches!(
            state.players[defender_idx].pending.active,
            Some(ActivePending::TacticDecision(PendingTacticDecision::SparingPower))
        ));

        // Step 1: discard Ruby Ring (choice_index 1).
        apply_action_for(
            &mut state,
            &mut undo,
            aggressor_idx,
            LegalAction::ResolveChoice { choice_index: 1 },
        );

        // Aggressor must retain control for the 4-color crystal choice while defender still waits.
        let defender_mid = enumerate_legal_actions_with_undo(&state, defender_idx, &undo);
        assert!(
            defender_mid.actions.is_empty(),
            "defender must wait until aggressor finishes the Artifact 4-color crystal choice (aggressor={aggressor_idx})"
        );
        let aggressor_mid = enumerate_legal_actions_with_undo(&state, aggressor_idx, &undo);
        assert!(
            aggressor_mid
                .actions
                .iter()
                .filter(|a| matches!(a, LegalAction::ResolveChoice { .. }))
                .count()
                == 4,
            "aggressor must receive 4 crystal color choices after discarding Ruby Ring"
        );

        // Step 2: choose Blue crystal (index 1 in ALL_BASIC_MANA_COLORS: Red, Blue, Green, White).
        apply_action_for(
            &mut state,
            &mut undo,
            aggressor_idx,
            LegalAction::ResolveChoice { choice_index: 1 },
        );
        assert_eq!(state.players[aggressor_idx].crystals.blue, 1);
        assert!(state.players[aggressor_idx].pending.active.is_none());

        // Defender then cleanly receives ChoosePvpAttendance.
        let defender_after = enumerate_legal_actions_with_undo(&state, defender_idx, &undo);
        assert!(
            defender_after.actions.iter().any(|a| matches!(
                a,
                LegalAction::ChoosePvpAttendance {
                    attendance: PvpDefenderAttendance::Full | PvpDefenderAttendance::Partial
                }
            )),
            "defender must receive ChoosePvpAttendance after aggressor finishes Artifact crystal choice"
        );
    }
}
