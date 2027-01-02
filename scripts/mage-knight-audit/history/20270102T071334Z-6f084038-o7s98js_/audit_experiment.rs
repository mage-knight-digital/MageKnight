use arrayvec::ArrayVec;
use mk_data::cards::{
    CARD_MANA_CLAIM, CARD_MARCH, CARD_PROMISE, CARD_RAGE, CARD_STAMINA, CARD_SWIFTNESS, CARD_WOUND,
};
use mk_data::enemies::ENEMY_GUARDSMEN;
use mk_data::enemy_piles::format_enemy_token_id;
use mk_data::scenarios::{
    full_cooperation_2p, volkares_return_blitz_2p, SCENARIO_FULL_COOPERATION_2P,
    SCENARIO_VOLKARES_RETURN_BLITZ_2P,
};
use mk_data::tactics::{
    TACTIC_EARLY_BIRD, TACTIC_GREAT_START, TACTIC_LONG_NIGHT, TACTIC_MANA_SEARCH,
    TACTIC_MIDNIGHT_MEDITATION, TACTIC_SPARING_POWER, TACTIC_THE_RIGHT_MOMENT,
};
use mk_engine::action_pipeline::apply_checked_action;
use mk_engine::legal_actions::enumerate_legal_actions_with_undo;
use mk_engine::setup::{create_multiplayer_game, place_initial_tiles};
use mk_engine::undo::UndoStack;
use mk_types::enums::{
    BasicManaColor, EnemyColor, Hero, ManaColor, RoundPhase, SidewaysAs, SiteType, Terrain, TileId,
    TimeOfDay,
};
use mk_types::hex::HexCoord;
use mk_types::ids::{CardId, EnemyTokenId, ModifierId, SourceDieId, TacticId};
use mk_types::legal_action::{LegalAction, VolkareAttackDecision};
use mk_types::modifier::{
    ActiveModifier, ModifierDuration, ModifierEffect, ModifierScope, ModifierSource,
};
use mk_types::pending::{ActivePending, PendingTacticDecision};
use mk_types::state::{
    Crystals, GameState, HexEnemy, HexState, PlayerFlags, Site, SourceDie,
};

fn apply_ok(state: &mut GameState, undo: &mut UndoStack, seat: usize, action: &LegalAction) {
    let epoch = state.action_epoch;
    apply_checked_action(state, undo, seat, action, epoch).unwrap_or_else(|err| {
        panic!("expected legal action {action:?} for seat {seat} to succeed, got {err:?}")
    });
}

fn make_die(id: &str, color: ManaColor) -> SourceDie {
    SourceDie {
        id: SourceDieId::from(id),
        color,
        is_depleted: false,
        taken_by_player_id: None,
    }
}

fn setup_2p_coop_city(
    heroes: [Hero; 2],
    proposer_idx: usize,
    city_pos: HexCoord,
) -> (GameState, UndoStack) {
    let mut state =
        create_multiplayer_game(42, &heroes, full_cooperation_2p(), SCENARIO_FULL_COOPERATION_2P);
    let mut undo = UndoStack::new();
    state.scenario_config.cities_can_be_entered = true;

    let first_selector_id = state.current_tactic_selector.clone().expect("first selector");
    let first_sel_idx = state
        .players
        .iter()
        .position(|p| p.id == first_selector_id)
        .unwrap();
    let second_sel_idx = 1 - first_sel_idx;
    let (t_first, t_second) = if first_sel_idx == proposer_idx {
        (TACTIC_EARLY_BIRD, TACTIC_GREAT_START)
    } else {
        (TACTIC_GREAT_START, TACTIC_EARLY_BIRD)
    };
    apply_ok(
        &mut state,
        &mut undo,
        first_sel_idx,
        &LegalAction::SelectTactic {
            tactic_id: TacticId::from(t_first),
        },
    );
    apply_ok(
        &mut state,
        &mut undo,
        second_sel_idx,
        &LegalAction::SelectTactic {
            tactic_id: TacticId::from(t_second),
        },
    );
    assert_eq!(state.round_phase, RoundPhase::PlayerTurns);

    let proposer_id = state.players[proposer_idx].id.clone();
    let proposer_slot = state
        .turn_order
        .iter()
        .position(|id| *id == proposer_id)
        .expect("proposer in turn_order");
    state.current_player_index = proposer_slot as u32;

    let neighbors = city_pos.neighbors();
    let mut city_enemies = ArrayVec::new();
    city_enemies.push(HexEnemy {
        token_id: EnemyTokenId::from(format_enemy_token_id(ENEMY_GUARDSMEN, 1)),
        color: EnemyColor::Gray,
        is_revealed: true,
    });
    city_enemies.push(HexEnemy {
        token_id: EnemyTokenId::from(format_enemy_token_id(ENEMY_GUARDSMEN, 2)),
        color: EnemyColor::Gray,
        is_revealed: true,
    });
    state.map.hexes.insert(
        city_pos.key(),
        HexState {
            coord: city_pos,
            terrain: Terrain::Plains,
            tile_id: TileId::StartingA,
            site: Some(Site {
                site_type: SiteType::City,
                owner: None,
                is_conquered: false,
                is_burned: false,
                is_secret: false,
                city_color: Some(BasicManaColor::Blue),
                mine_color: None,
                deep_mine_colors: None,
            }),
            rampaging_enemies: ArrayVec::new(),
            enemies: city_enemies,
            ruins_token: None,
            shield_tokens: Vec::new(),
        },
    );
    for &adj in &[neighbors[0], neighbors[1]] {
        state.map.hexes.entry(adj.key()).or_insert(HexState {
            coord: adj,
            terrain: Terrain::Plains,
            tile_id: TileId::StartingA,
            site: None,
            rampaging_enemies: ArrayVec::new(),
            enemies: ArrayVec::new(),
            ruins_token: None,
            shield_tokens: Vec::new(),
        });
    }
    state.players[0].position = Some(neighbors[0]);
    state.players[1].position = Some(neighbors[1]);

    for player in &mut state.players {
        player.deck = vec![CardId::from(CARD_MARCH); 10];
        player.hand = vec![
            CardId::from(CARD_MARCH),
            CardId::from(CARD_SWIFTNESS),
            CardId::from(CARD_STAMINA),
            CardId::from(CARD_PROMISE),
            CardId::from(CARD_RAGE),
        ];
        player.pure_mana.clear();
        player.crystals = Crystals::default();
    }
    state.source.dice = vec![
        make_die("d_red", ManaColor::Red),
        make_die("d_blue", ManaColor::Blue),
        make_die("d_green", ManaColor::Green),
        make_die("d_white", ManaColor::White),
    ];

    (state, undo)
}

fn setup_2p_volkare_coop(
    heroes: [Hero; 2],
    proposer_idx: usize,
) -> (GameState, UndoStack, HexCoord) {
    let mut state = create_multiplayer_game(
        42,
        &heroes,
        volkares_return_blitz_2p(),
        SCENARIO_VOLKARES_RETURN_BLITZ_2P,
    );
    place_initial_tiles(&mut state);
    let mut undo = UndoStack::new();

    for _ in 0..2 {
        let sel_id = state.current_tactic_selector.clone().expect("selector");
        let sel_idx = state.players.iter().position(|p| p.id == sel_id).unwrap();
        let legal = enumerate_legal_actions_with_undo(&state, sel_idx, &undo).actions;
        let preferred = if sel_idx == proposer_idx {
            TACTIC_EARLY_BIRD
        } else {
            TACTIC_GREAT_START
        };
        let pick = legal
            .iter()
            .find(|a| matches!(a, LegalAction::SelectTactic { tactic_id } if tactic_id.as_str() == preferred))
            .or_else(|| legal.first())
            .cloned()
            .unwrap();
        apply_ok(&mut state, &mut undo, sel_idx, &pick);
    }
    assert_eq!(state.round_phase, RoundPhase::PlayerTurns);

    let prop_id = state.players[proposer_idx].id.clone();
    let inv_id = state.players[1 - proposer_idx].id.clone();
    state.turn_order = vec![prop_id, inv_id];
    state.current_player_index = 0;

    let volkare_coord = state.volkare.as_ref().unwrap().position.unwrap();
    let neighbors = volkare_coord.neighbors();
    for &adj in &[neighbors[0], neighbors[1]] {
        state.map.hexes.insert(
            adj.key(),
            HexState {
                coord: adj,
                terrain: Terrain::Plains,
                tile_id: TileId::StartingB,
                site: None,
                rampaging_enemies: ArrayVec::new(),
                enemies: ArrayVec::new(),
                ruins_token: None,
                shield_tokens: Vec::new(),
            },
        );
    }
    state.players[0].position = Some(neighbors[0]);
    state.players[1].position = Some(neighbors[1]);
    for player in &mut state.players {
        player.deck = vec![CardId::from(CARD_MARCH); 10];
        player.hand = vec![
            CardId::from(CARD_MARCH),
            CardId::from(CARD_SWIFTNESS),
            CardId::from(CARD_STAMINA),
            CardId::from(CARD_PROMISE),
            CardId::from(CARD_RAGE),
        ];
        player.pure_mana.clear();
        player.crystals = Crystals::default();
    }
    state.source.dice = vec![
        make_die("d_red", ManaColor::Red),
        make_die("d_blue", ManaColor::Blue),
        make_die("d_green", ManaColor::Green),
        make_die("d_white", ManaColor::White),
    ];

    (state, undo, volkare_coord)
}

fn propose_and_accept_city(
    state: &mut GameState,
    undo: &mut UndoStack,
    proposer_idx: usize,
    invitee_idx: usize,
    city_pos: HexCoord,
) {
    apply_ok(
        state,
        undo,
        proposer_idx,
        &LegalAction::ProposeCooperativeAssault {
            hex_coord: city_pos,
            invited_player_idxs: vec![invitee_idx],
            distribution: vec![(proposer_idx, 1), (invitee_idx, 1)],
        },
    );
    apply_ok(
        state,
        undo,
        invitee_idx,
        &LegalAction::RespondToCooperativeProposal { accept: true },
    );
}

fn propose_and_accept_volkare(
    state: &mut GameState,
    undo: &mut UndoStack,
    proposer_idx: usize,
    invitee_idx: usize,
) {
    let legal = enumerate_legal_actions_with_undo(state, proposer_idx, undo).actions;
    let propose = legal
        .iter()
        .find(|a| {
            matches!(
                a,
                LegalAction::ProposeVolkareCoop {
                    invited_player_idxs,
                    ..
                } if invited_player_idxs == &vec![invitee_idx]
            )
        })
        .cloned()
        .expect("ProposeVolkareCoop should be legal");
    apply_ok(state, undo, proposer_idx, &propose);
    apply_ok(
        state,
        undo,
        invitee_idx,
        &LegalAction::RespondToVolkareCoop { accept: true },
    );
}

fn enter_target_and_finish_combat(
    state: &mut GameState,
    undo: &mut UndoStack,
    seat: usize,
    target: HexCoord,
) {
    loop {
        let legal = enumerate_legal_actions_with_undo(state, seat, undo).actions;
        if let Some(mv) = legal
            .iter()
            .find(|a| matches!(a, LegalAction::Move { target: t, .. } if *t == target))
            .cloned()
        {
            apply_ok(state, undo, seat, &mv);
            break;
        }
        let step = legal
            .iter()
            .find(|a| matches!(a, LegalAction::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_MARCH))
            .or_else(|| {
                legal.iter().find(|a| {
                    matches!(
                        a,
                        LegalAction::PlayCardSideways {
                            sideways_as: SidewaysAs::Move,
                            ..
                        }
                    )
                })
            })
            .cloned()
            .expect("Move generation action available");
        apply_ok(state, undo, seat, &step);
    }
    while state.combat.is_some() {
        let legal = enumerate_legal_actions_with_undo(state, seat, undo).actions;
        let next = legal
            .iter()
            .find(|a| matches!(a, LegalAction::AssignDamageToHero { .. }))
            .cloned()
            .unwrap_or(LegalAction::EndCombatPhase);
        apply_ok(state, undo, seat, &next);
    }
}

// =============================================================================
// PASSING CONTROLS
// =============================================================================

#[test]
fn control_1883_invitee_can_play_move_cards_in_city_and_volkare_coop_pre_move_both_initiatives() {
    let city_pos = HexCoord::new(2, 0);
    for proposer_idx in [0usize, 1usize] {
        let invitee_idx = 1 - proposer_idx;
        let (mut state, mut undo) =
            setup_2p_coop_city([Hero::Arythea, Hero::Tovak], proposer_idx, city_pos);
        // Before proposing: proposer IS allowed PlayCardBasic(March)
        assert!(enumerate_legal_actions_with_undo(&state, proposer_idx, &undo)
            .actions
            .contains(&LegalAction::PlayCardBasic {
                hand_index: 0,
                card_id: CardId::from(CARD_MARCH),
            }));
        propose_and_accept_city(&mut state, &mut undo, proposer_idx, invitee_idx, city_pos);
        enter_target_and_finish_combat(&mut state, &mut undo, proposer_idx, city_pos);

        let inv_menu = enumerate_legal_actions_with_undo(&state, invitee_idx, &undo).actions;
        assert!(inv_menu.contains(&LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_MARCH),
        }));
        assert!(inv_menu.contains(&LegalAction::PlayCardPowered {
            hand_index: 0,
            card_id: CardId::from(CARD_MARCH),
            mana_color: Some(BasicManaColor::Green),
        }));
    }

    for proposer_idx in [0usize, 1usize] {
        let invitee_idx = 1 - proposer_idx;
        let (mut state, mut undo, volk_pos) =
            setup_2p_volkare_coop([Hero::Arythea, Hero::Tovak], proposer_idx);
        propose_and_accept_volkare(&mut state, &mut undo, proposer_idx, invitee_idx);
        enter_target_and_finish_combat(&mut state, &mut undo, proposer_idx, volk_pos);
        let inv_menu = enumerate_legal_actions_with_undo(&state, invitee_idx, &undo).actions;
        assert!(inv_menu.contains(&LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_MARCH),
        }));
    }
}

#[test]
fn control_1884a_volkare_defense_full_turn_grants_turn_start_glade_and_mana_claim_mana() {
    let (mut state, mut undo, volkare_coord) =
        setup_2p_volkare_coop([Hero::Arythea, Hero::Norowas], 0);
    state.time_of_day = TimeOfDay::Day;
    let p0_pos = state.players[0].position.unwrap();
    state.map.hexes.get_mut(&p0_pos.key()).unwrap().site = Some(Site {
        site_type: SiteType::MagicalGlade,
        owner: None,
        is_conquered: false,
        is_burned: false,
        is_secret: false,
        city_color: None,
        mine_color: None,
        deep_mine_colors: None,
    });
    let p0_id = state.players[0].id.clone();
    state.active_modifiers.push(ActiveModifier {
        id: ModifierId::from("mc_sustained_def_ctrl"),
        source: ModifierSource::Card {
            card_id: CardId::from(CARD_MANA_CLAIM),
            player_id: p0_id.clone(),
        },
        duration: ModifierDuration::Round,
        scope: ModifierScope::SelfScope,
        effect: ModifierEffect::ManaClaimSustained {
            color: BasicManaColor::Blue,
            claimed_die_id: SourceDieId::from("d_claimed"),
        },
        created_at_round: 1,
        created_by_player_id: p0_id,
    });
    let volk_id = mk_types::ids::PlayerId::from(mk_engine::volkare::VOLKARE_ACTOR_ID);
    state.turn_order = vec![volk_id, state.players[0].id.clone(), state.players[1].id.clone()];
    state.current_player_index = 0;

    let opts = mk_engine::volkare_coop::VolkareCoopDefenseOptions {
        defender_player_idxs: vec![0, 1],
        combat_hex_coord: volkare_coord,
    };
    mk_engine::volkare_coop::initiate_volkare_cooperative_defense(&mut state, opts).unwrap();
    let solo_def_propose = enumerate_legal_actions_with_undo(&state, 0, &undo)
        .actions
        .into_iter()
        .find(|a| matches!(a, LegalAction::ProposeVolkareCoop { invited_player_idxs, .. } if invited_player_idxs.is_empty()))
        .expect("Solo defense split legal");
    apply_ok(&mut state, &mut undo, 0, &solo_def_propose);
    apply_ok(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ResolveVolkareAttack {
            decision: VolkareAttackDecision::FaceVolkareFullTurn,
        },
    );

    let colors: Vec<_> = state.players[0].pure_mana.iter().map(|m| m.color).collect();
    assert!(colors.contains(&ManaColor::Gold) && colors.contains(&ManaColor::Blue));
    assert!(state.players[0].flags.contains(PlayerFlags::TOOK_TURN_IN_ADVANCE));
}

#[test]
fn control_1886_volkare_coop_pre_move_enumerates_and_executes_mana_search_and_tactics_with_guards() {
    // 1. Mana Search in Volkare Coop Pre-Move (proposer & invitee), and SubsetConfirm resumes Pre-Move!
    {
        let (mut state, mut undo, volk_pos) =
            setup_2p_volkare_coop([Hero::Arythea, Hero::Tovak], 0);
        state.time_of_day = TimeOfDay::Night;
        for seat in [0usize, 1usize] {
            state.players[seat].selected_tactic = Some(TacticId::from(TACTIC_MANA_SEARCH));
            state.players[seat].flags.remove(PlayerFlags::TACTIC_FLIPPED);
        }
        propose_and_accept_volkare(&mut state, &mut undo, 0, 1);

        // Proposer executes InitiateManaSearch -> SubsetSelect -> SubsetConfirm -> back in Pre-Move!
        assert!(enumerate_legal_actions_with_undo(&state, 0, &undo)
            .actions
            .contains(&LegalAction::InitiateManaSearch));
        apply_ok(&mut state, &mut undo, 0, &LegalAction::InitiateManaSearch);
        apply_ok(&mut state, &mut undo, 0, &LegalAction::SubsetSelect { index: 0 });
        apply_ok(&mut state, &mut undo, 0, &LegalAction::SubsetConfirm);
        assert!(state.pending_volkare_coop.is_some() && state.combat.is_none());
        assert!(!enumerate_legal_actions_with_undo(&state, 0, &undo)
            .actions
            .contains(&LegalAction::InitiateManaSearch));

        // Invitee also gets InitiateManaSearch in Pre-Move!
        enter_target_and_finish_combat(&mut state, &mut undo, 0, volk_pos);
        assert!(enumerate_legal_actions_with_undo(&state, 1, &undo)
            .actions
            .contains(&LegalAction::InitiateManaSearch));
    }

    // 2. The Right Moment allowed for proposer, BLOCKED for flipped invitee!
    {
        let (mut state, mut undo, volk_pos) =
            setup_2p_volkare_coop([Hero::Arythea, Hero::Tovak], 0);
        state.time_of_day = TimeOfDay::Day;
        for seat in [0usize, 1usize] {
            state.players[seat].selected_tactic = Some(TacticId::from(TACTIC_THE_RIGHT_MOMENT));
            state.players[seat].flags.remove(PlayerFlags::TACTIC_FLIPPED);
        }
        propose_and_accept_volkare(&mut state, &mut undo, 0, 1);
        assert!(enumerate_legal_actions_with_undo(&state, 0, &undo)
            .actions
            .contains(&LegalAction::ActivateTactic));
        enter_target_and_finish_combat(&mut state, &mut undo, 0, volk_pos);
        assert!(!enumerate_legal_actions_with_undo(&state, 1, &undo)
            .actions
            .contains(&LegalAction::ActivateTactic));
    }

    // 3. Midnight Meditation BLOCKED for proposer after agreement, allowed for invitee at Pre-Move start, executes SubsetConfirm & resumes Pre-Move!
    {
        let (mut state, mut undo, volk_pos) =
            setup_2p_volkare_coop([Hero::Arythea, Hero::Tovak], 0);
        state.time_of_day = TimeOfDay::Night;
        for seat in [0usize, 1usize] {
            state.players[seat].selected_tactic = Some(TacticId::from(TACTIC_MIDNIGHT_MEDITATION));
            state.players[seat].flags.remove(PlayerFlags::TACTIC_FLIPPED);
        }
        propose_and_accept_volkare(&mut state, &mut undo, 0, 1);
        assert!(!enumerate_legal_actions_with_undo(&state, 0, &undo)
            .actions
            .contains(&LegalAction::ActivateTactic));
        enter_target_and_finish_combat(&mut state, &mut undo, 0, volk_pos);

        assert!(enumerate_legal_actions_with_undo(&state, 1, &undo)
            .actions
            .contains(&LegalAction::ActivateTactic));
        apply_ok(&mut state, &mut undo, 1, &LegalAction::ActivateTactic);
        apply_ok(&mut state, &mut undo, 1, &LegalAction::SubsetSelect { index: 0 });
        apply_ok(&mut state, &mut undo, 1, &LegalAction::SubsetConfirm);
        assert!(state.pending_volkare_coop.is_some() && state.combat.is_none());
        assert!(enumerate_legal_actions_with_undo(&state, 1, &undo)
            .actions
            .contains(&LegalAction::PlayCardBasic {
                hand_index: 0,
                card_id: state.players[1].hand[0].clone(),
            }));
    }

    // 4. Long Night allowed for both proposer and invitee in Volkare Coop Pre-Move when deck empty!
    {
        let (mut state, mut undo, volk_pos) =
            setup_2p_volkare_coop([Hero::Arythea, Hero::Tovak], 0);
        state.time_of_day = TimeOfDay::Night;
        for seat in [0usize, 1usize] {
            state.players[seat].selected_tactic = Some(TacticId::from(TACTIC_LONG_NIGHT));
            state.players[seat].flags.remove(PlayerFlags::TACTIC_FLIPPED);
            state.players[seat].deck.clear();
            state.players[seat].discard = vec![CardId::from(CARD_MARCH); 4];
        }
        propose_and_accept_volkare(&mut state, &mut undo, 0, 1);
        assert!(enumerate_legal_actions_with_undo(&state, 0, &undo)
            .actions
            .contains(&LegalAction::ActivateTactic));
        enter_target_and_finish_combat(&mut state, &mut undo, 0, volk_pos);
        assert!(enumerate_legal_actions_with_undo(&state, 1, &undo)
            .actions
            .contains(&LegalAction::ActivateTactic));
    }
}

// =============================================================================
// FAILING BUG WITNESSES
// =============================================================================

fn assert_1883_proposer_can_play_march_basic_in_coop_pre_move(proposer_idx: usize) {
    let city_pos = HexCoord::new(2, 0);
    let invitee_idx = 1 - proposer_idx;
    let (mut state, mut undo) =
        setup_2p_coop_city([Hero::Arythea, Hero::Tovak], proposer_idx, city_pos);
    state.players[proposer_idx].hand = vec![
        CardId::from(CARD_MARCH),
        CardId::from(CARD_WOUND),
        CardId::from(CARD_WOUND),
    ];
    propose_and_accept_city(&mut state, &mut undo, proposer_idx, invitee_idx, city_pos);
    let prop_menu = enumerate_legal_actions_with_undo(&state, proposer_idx, &undo).actions;
    assert!(
        prop_menu.contains(&LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_MARCH),
        }),
        "#1883 proposer={proposer_idx}: March basic blocked in City Coop Pre-Move (menu={prop_menu:?})"
    );
}

#[test]
fn bug_1883_proposer_0_blocked_from_move_cards_in_coop_pre_move() {
    assert_1883_proposer_can_play_march_basic_in_coop_pre_move(0);
}

#[test]
fn bug_1883_proposer_1_blocked_from_move_cards_in_coop_pre_move() {
    assert_1883_proposer_can_play_march_basic_in_coop_pre_move(1);
}

fn assert_1884a_invitee_gets_turn_start_effects(proposer_idx: usize) {
    let city_pos = HexCoord::new(2, 0);
    let invitee_idx = 1 - proposer_idx;
    let (mut state, mut undo) =
        setup_2p_coop_city([Hero::Arythea, Hero::Norowas], proposer_idx, city_pos);
    state.time_of_day = TimeOfDay::Night;
    let inv_pos = state.players[invitee_idx].position.unwrap();
    state.map.hexes.get_mut(&inv_pos.key()).unwrap().site = Some(Site {
        site_type: SiteType::MagicalGlade,
        owner: None,
        is_conquered: false,
        is_burned: false,
        is_secret: false,
        city_color: None,
        mine_color: None,
        deep_mine_colors: None,
    });
    let inv_id = state.players[invitee_idx].id.clone();
    state.active_modifiers.push(ActiveModifier {
        id: ModifierId::from("mc_sustained_1884a"),
        source: ModifierSource::Card {
            card_id: CardId::from(CARD_MANA_CLAIM),
            player_id: inv_id.clone(),
        },
        duration: ModifierDuration::Round,
        scope: ModifierScope::SelfScope,
        effect: ModifierEffect::ManaClaimSustained {
            color: BasicManaColor::Blue,
            claimed_die_id: SourceDieId::from("d_claimed"),
        },
        created_at_round: 1,
        created_by_player_id: inv_id,
    });
    state.players[invitee_idx].selected_tactic = Some(TacticId::from(TACTIC_SPARING_POWER));
    state.players[invitee_idx]
        .flags
        .remove(PlayerFlags::TACTIC_FLIPPED);

    propose_and_accept_city(&mut state, &mut undo, proposer_idx, invitee_idx, city_pos);
    enter_target_and_finish_combat(&mut state, &mut undo, proposer_idx, city_pos);

    let inv_mana = &state.players[invitee_idx].pure_mana;
    let has_sparing = matches!(
        state.players[invitee_idx].pending.active,
        Some(ActivePending::TacticDecision(PendingTacticDecision::SparingPower))
    );
    assert!(
        inv_mana.iter().any(|t| t.color == ManaColor::Black)
            && inv_mana.iter().any(|t| t.color == ManaColor::Blue)
            && has_sparing,
        "#1884-A proposer={proposer_idx}: invitee missed Glade (Black), Mana Claim (Blue), and Sparing Power (got pure_mana={inv_mana:?}, has_sparing={has_sparing})"
    );
}

#[test]
fn bug_1884a_proposer_0_invitee_misses_turn_start_effects() {
    assert_1884a_invitee_gets_turn_start_effects(0);
}

#[test]
fn bug_1884a_proposer_1_invitee_misses_turn_start_effects() {
    assert_1884a_invitee_gets_turn_start_effects(1);
}

#[test]
fn bug_1886_city_coop_pre_move_omits_mana_search_and_activate_tactic() {
    let city_pos = HexCoord::new(2, 0);
    // Proposer Mana Search + Invitee Midnight Meditation
    let (mut state, mut undo) = setup_2p_coop_city([Hero::Arythea, Hero::Tovak], 0, city_pos);
    state.time_of_day = TimeOfDay::Night;
    state.players[0].selected_tactic = Some(TacticId::from(TACTIC_MANA_SEARCH));
    state.players[0].flags.remove(PlayerFlags::TACTIC_FLIPPED);
    state.players[1].selected_tactic = Some(TacticId::from(TACTIC_MIDNIGHT_MEDITATION));
    state.players[1].flags.remove(PlayerFlags::TACTIC_FLIPPED);

    propose_and_accept_city(&mut state, &mut undo, 0, 1, city_pos);
    let prop_menu = enumerate_legal_actions_with_undo(&state, 0, &undo).actions;
    assert!(
        prop_menu.contains(&LegalAction::InitiateManaSearch),
        "#1886: City Coop Pre-Move omitted InitiateManaSearch for proposer (menu={prop_menu:?})"
    );
}
