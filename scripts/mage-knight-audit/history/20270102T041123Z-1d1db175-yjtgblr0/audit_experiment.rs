use arrayvec::ArrayVec;
use mk_data::cards::{
    CARD_MAGIC_TALENT, CARD_MARCH, CARD_MAXIMAL_EFFECT, CARD_MIND_READ, CARD_PROMISE, CARD_RAGE,
    CARD_STAMINA, CARD_SWIFTNESS, CARD_TRANQUILITY,
};
use mk_data::enemies::{ENEMY_DIGGERS, ENEMY_GUARDSMEN, ENEMY_PROWLERS};
use mk_data::enemy_piles::format_enemy_token_id;
use mk_data::scenarios::{
    full_cooperation_2p, full_cooperation_3p, SCENARIO_FULL_COOPERATION_2P,
    SCENARIO_FULL_COOPERATION_3P,
};
use mk_data::skills::{
    SKILL_BRAEVALAR_NATURES_VENGEANCE, SKILL_NOROWAS_PRAYER_OF_WEATHER, SKILL_WOLFHAWK_WOLFS_HOWL,
};
use mk_data::tactics::{
    TACTIC_EARLY_BIRD, TACTIC_GREAT_START, TACTIC_MANA_SEARCH, TACTIC_MIDNIGHT_MEDITATION,
};
use mk_engine::action_pipeline::apply_checked_action;
use mk_engine::combat::{execute_enter_combat_entries, CombatEnemyEntry, EnterCombatOptions};
use mk_engine::legal_actions::enumerate_legal_actions_with_undo;
use mk_engine::setup::create_multiplayer_game;
use mk_engine::undo::UndoStack;
use mk_types::enums::{
    BasicManaColor, CombatPhase, EnemyColor, Hero, ManaColor, RoundPhase, SiteType, Terrain,
    TileId, TimeOfDay,
};
use mk_types::hex::HexCoord;
use mk_types::ids::{CardId, EnemyTokenId, ModifierId, SkillId, SourceDieId, TacticId};
use mk_types::legal_action::LegalAction;
use mk_types::modifier::{
    ActiveModifier, ModifierDuration, ModifierEffect, ModifierScope, ModifierSource,
};
use mk_types::pending::{ActivePending, ChoiceResolution};
use mk_types::state::{
    Crystals, GameState, HexEnemy, HexState, ManaToken, ManaTokenSource, PlayerFlags, Site,
    SourceDie,
};

fn apply_ok(
    state: &mut GameState,
    undo: &mut UndoStack,
    player_idx: usize,
    action: &LegalAction,
) {
    let epoch = state.action_epoch;
    apply_checked_action(state, undo, player_idx, action, epoch).unwrap_or_else(|err| {
        panic!("expected legal action {action:?} for seat {player_idx} to succeed, got {err:?}")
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

    // Select tactics so `proposer_idx` goes first in Round Order (testing both normal & reversed initiative).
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

    // Ensure proposer is currently active in turn_order.
    let proposer_id = state.players[proposer_idx].id.clone();
    let proposer_slot = state
        .turn_order
        .iter()
        .position(|id| *id == proposer_id)
        .expect("proposer in turn_order");
    state.current_player_index = proposer_slot as u32;

    // Place unconquered Blue City with 2 revealed garrison defenders and 2 adjacent Plains hexes.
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

    // Give both players clean decks & hands so no empty-deck forfeit interferes.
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
        make_die("d_white", ManaColor::White),
    ];

    (state, undo)
}

fn propose_and_accept_coop(
    state: &mut GameState,
    undo: &mut UndoStack,
    proposer_idx: usize,
    invitee_idx: usize,
    city_pos: HexCoord,
) {
    let propose = LegalAction::ProposeCooperativeAssault {
        hex_coord: city_pos,
        invited_player_idxs: vec![invitee_idx],
        distribution: vec![(proposer_idx, 1), (invitee_idx, 1)],
    };
    apply_ok(state, undo, proposer_idx, &propose);

    // Check legal menus for both seats during modal proposal gate.
    let prop_menu = enumerate_legal_actions_with_undo(state, proposer_idx, undo).actions;
    let inv_menu = enumerate_legal_actions_with_undo(state, invitee_idx, undo).actions;
    assert!(prop_menu.contains(&LegalAction::CancelCooperativeProposal));
    assert!(!prop_menu.contains(&LegalAction::EndTurn));
    assert!(inv_menu.contains(&LegalAction::RespondToCooperativeProposal { accept: true }));
    assert!(inv_menu.contains(&LegalAction::RespondToCooperativeProposal { accept: false }));

    apply_ok(
        state,
        undo,
        invitee_idx,
        &LegalAction::RespondToCooperativeProposal { accept: true },
    );
    assert!(state.cooperative_assault.is_some());
    assert!(state.combat.is_none());
}

fn gain_move_for_city_entry(state: &mut GameState, undo: &mut UndoStack, seat: usize) {
    while state.players[seat].move_points < 2 {
        let legal = enumerate_legal_actions_with_undo(state, seat, undo).actions;
        if let Some(play_march) = legal.iter().find(|a| {
            matches!(a, LegalAction::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_MARCH)
        }) {
            apply_ok(state, undo, seat, play_march);
        } else {
            let sideways = legal
                .iter()
                .find(|a| {
                    matches!(
                        a,
                        LegalAction::PlayCardSideways {
                            sideways_as: mk_types::enums::SidewaysAs::Move,
                            ..
                        }
                    )
                })
                .cloned()
                .expect("Move action available to enter city");
            apply_ok(state, undo, seat, &sideways);
        }
    }
}

fn enter_city_and_finish_combat(
    state: &mut GameState,
    undo: &mut UndoStack,
    seat: usize,
    city_pos: HexCoord,
) {
    gain_move_for_city_entry(state, undo, seat);
    apply_ok(
        state,
        undo,
        seat,
        &LegalAction::Move {
            target: city_pos,
            cost: 2,
        },
    );
    assert!(state.combat.is_some());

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

#[test]
fn control_coop_mind_read_continuation_and_dummy_turn_both_initiatives() {
    let city_pos = HexCoord::new(2, 0);

    for proposer_idx in [0usize, 1usize] {
        let invitee_idx = 1 - proposer_idx;
        let (mut state, mut undo) =
            setup_2p_coop_city([Hero::Arythea, Hero::Tovak], proposer_idx, city_pos);

        // Place Dummy explicitly between proposer and invitee in turn_order.
        let dummy_id = mk_types::ids::PlayerId::from(mk_engine::dummy_player::DUMMY_PLAYER_ID);
        let prop_id = state.players[proposer_idx].id.clone();
        let inv_id = state.players[invitee_idx].id.clone();
        state.turn_order = vec![prop_id.clone(), dummy_id, inv_id.clone()];
        state.current_player_index = 0;

        propose_and_accept_coop(&mut state, &mut undo, proposer_idx, invitee_idx, city_pos);

        // Setup Maximal Effect -> Magic Talent -> Mind Read with a 2-step continuation during proposer's Pre-Move.
        state.offers.spells = vec![CardId::from(CARD_MIND_READ)];
        state.players[proposer_idx].hand = vec![
            CardId::from(CARD_MAXIMAL_EFFECT),
            CardId::from(CARD_MAGIC_TALENT),
            CardId::from(CARD_PROMISE),
            CardId::from(CARD_PROMISE),
            CardId::from(CARD_MARCH),
            CardId::from(CARD_MARCH),
        ];
        state.players[proposer_idx].pure_mana = vec![
            ManaToken {
                color: ManaColor::White,
                source: ManaTokenSource::Effect,
                cannot_power_spells: false,
            },
            ManaToken {
                color: ManaColor::White,
                source: ManaTokenSource::Effect,
                cannot_power_spells: false,
            },
        ];
        // Invitee holds 2 distinct Green cards (March + Tranquility) so Mind Read (Green) pauses on MindReadRivalDiscard.
        state.players[invitee_idx].hand = vec![
            CardId::from(CARD_MARCH),
            CardId::from(CARD_TRANQUILITY),
            CardId::from(CARD_MARCH),
        ];

        // Before interruption: proposer has legal actions, invitee has none.
        assert!(!enumerate_legal_actions_with_undo(&state, proposer_idx, &undo).actions.is_empty());
        assert!(enumerate_legal_actions_with_undo(&state, invitee_idx, &undo).actions.is_empty());

        // Play Maximal Effect basic -> select Magic Talent (index 0 after Maximal Effect leaves hand).
        apply_ok(
            &mut state,
            &mut undo,
            proposer_idx,
            &LegalAction::PlayCardBasic {
                hand_index: 0,
                card_id: CardId::from(CARD_MAXIMAL_EFFECT),
            },
        );
        apply_ok(
            &mut state,
            &mut undo,
            proposer_idx,
            &LegalAction::ResolveMaximalEffect { hand_index: 0 },
        );
        // Magic Talent #1 auto-selects Promise & Mind Read (White token -> ManaSourceSelect if White die also exists).
        if let Some(ActivePending::Choice(c)) = &state.players[proposer_idx].pending.active {
            if matches!(c.resolution, ChoiceResolution::MagicTalentDiscardSelect { .. }) {
                apply_ok(&mut state, &mut undo, proposer_idx, &LegalAction::ResolveChoice { choice_index: 0 });
            }
        }
        if let Some(ActivePending::Choice(c)) = &state.players[proposer_idx].pending.active {
            if matches!(c.resolution, ChoiceResolution::ManaSourceSelect { .. }) {
                apply_ok(&mut state, &mut undo, proposer_idx, &LegalAction::ResolveChoice { choice_index: 0 });
            }
        }
        // MindReadColorSelect on proposer: pick Green (index 2 in [Red, Blue, Green, White]).
        assert!(matches!(
            &state.players[proposer_idx].pending.active,
            Some(ActivePending::Choice(c)) if matches!(c.resolution, ChoiceResolution::MindReadColorSelect { .. })
        ));
        apply_ok(&mut state, &mut undo, proposer_idx, &LegalAction::ResolveChoice { choice_index: 2 });

        // DURING interruption: ONLY invitee has MindReadRivalDiscard; proposer has empty menu!
        assert!(
            enumerate_legal_actions_with_undo(&state, proposer_idx, &undo).actions.is_empty(),
            "proposer {proposer_idx} must wait during invitee's MindReadRivalDiscard"
        );
        let inv_interrupt_menu = enumerate_legal_actions_with_undo(&state, invitee_idx, &undo).actions;
        assert_eq!(inv_interrupt_menu.len(), 3, "invitee {invitee_idx} must choose which Green card to discard");

        // Invitee resolves discard -> continuation (Magic Talent #2) must return to PROPOSER, not invitee!
        apply_ok(&mut state, &mut undo, invitee_idx, &LegalAction::ResolveChoice { choice_index: 1 });
        assert!(
            enumerate_legal_actions_with_undo(&state, invitee_idx, &undo).actions.is_empty(),
            "invitee {invitee_idx} must not receive proposer's continuation"
        );
        assert!(
            state.players[proposer_idx].pending.has_active(),
            "proposer {proposer_idx} must receive the resumed Magic Talent #2 continuation"
        );

        // Drain remaining Mind Read #2 choice on proposer (pick Blue so invitee reveals hand immediately).
        if let Some(ActivePending::Choice(c)) = &state.players[proposer_idx].pending.active {
            if matches!(c.resolution, ChoiceResolution::ManaSourceSelect { .. }) {
                apply_ok(&mut state, &mut undo, proposer_idx, &LegalAction::ResolveChoice { choice_index: 0 });
            }
        }
        apply_ok(&mut state, &mut undo, proposer_idx, &LegalAction::ResolveChoice { choice_index: 1 });
        // No 3rd Promise in hand, so Magic Talent #3 skips cleanly and proposer resumes Pre-Move.
        assert!(!state.players[proposer_idx].pending.has_active());
        assert!(state.cooperative_assault.is_some());

        // Complete both assault legs and Step 8; verify Dummy executes once and turn returns to proposer.
        let dummy_deck_before = state.dummy_player.as_ref().expect("dummy").deck.len();
        enter_city_and_finish_combat(&mut state, &mut undo, proposer_idx, city_pos);
        enter_city_and_finish_combat(&mut state, &mut undo, invitee_idx, city_pos);
        assert!(state.pending_cooperative_assault_end_turn.is_some());
        apply_ok(&mut state, &mut undo, proposer_idx, &LegalAction::EndTurn);
        apply_ok(&mut state, &mut undo, invitee_idx, &LegalAction::EndTurn);

        assert!(state.pending_cooperative_assault_end_turn.is_none());
        let dummy_deck_after = state.dummy_player.as_ref().expect("dummy").deck.len();
        assert!(dummy_deck_after < dummy_deck_before, "Dummy must take its turn between proposer and skipped invitee");
        assert_eq!(
            state.turn_order[state.current_player_index as usize], prop_id,
            "after Dummy turn + invitee flipped-token skip, turn must return to proposer {proposer_idx}"
        );
    }
}

#[test]
fn control_wolfs_howl_return_is_blocked_for_non_active_seat_in_coop_combat() {
    let city_pos = HexCoord::new(2, 0);
    let (mut state, mut undo) =
        setup_2p_coop_city([Hero::Wolfhawk, Hero::Tovak], 0, city_pos);
    state.players[0].skills.push(SkillId::from(SKILL_WOLFHAWK_WOLFS_HOWL));

    propose_and_accept_coop(&mut state, &mut undo, 0, 1, city_pos);
    // Proposer activates Wolf's Howl in Pre-Move -> places in center, then enters city combat.
    apply_ok(
        &mut state,
        &mut undo,
        0,
        &LegalAction::UseSkill {
            skill_id: SkillId::from(SKILL_WOLFHAWK_WOLFS_HOWL),
        },
    );
    gain_move_for_city_entry(&mut state, &mut undo, 0);
    apply_ok(&mut state, &mut undo, 0, &LegalAction::Move { target: city_pos, cost: 2 });
    assert!(state.combat.is_some());

    // Waiting invitee (seat 1) must NOT be offered ReturnInteractiveSkill(WolfsHowl) during seat 0's combat.
    let seat1_menu = enumerate_legal_actions_with_undo(&state, 1, &undo).actions;
    assert!(
        !seat1_menu.contains(&LegalAction::ReturnInteractiveSkill {
            skill_id: SkillId::from(SKILL_WOLFHAWK_WOLFS_HOWL),
        }),
        "Control: Wolf's Howl is properly gated off for non-active seat 1 during seat 0's coop combat"
    );
}

#[test]
fn bug_coop_invitee_misses_turn_start_glade_and_mana_claim_mana() {
    let city_pos = HexCoord::new(2, 0);
    let (mut state, mut undo) = setup_2p_coop_city([Hero::Arythea, Hero::Norowas], 0, city_pos);
    state.time_of_day = TimeOfDay::Day;

    // Place invitee (seat 1) on a Magical Glade adjacent to the city, and give them Mana Claim Sustained (Blue).
    let inv_pos = state.players[1].position.unwrap();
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
    let inv_id = state.players[1].id.clone();
    state.active_modifiers.push(ActiveModifier {
        id: ModifierId::from("mc_sustained_seat1"),
        source: ModifierSource::Card {
            card_id: CardId::from(mk_data::cards::CARD_MANA_CLAIM),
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

    propose_and_accept_coop(&mut state, &mut undo, 0, 1, city_pos);
    // Proposer finishes their combat leg and hands control to invitee's Pre-Move window.
    enter_city_and_finish_combat(&mut state, &mut undo, 0, city_pos);
    assert!(state.cooperative_assault.is_some());
    assert!(state.combat.is_none());

    // Per Rulebook Coop Assault §6b ("all effects they could use before, at the start of, or during their turns"),
    // invitee's cooperative turn MUST grant Magical Glade Gold mana and Mana Claim Sustained Blue mana.
    let inv_mana = &state.players[1].pure_mana;
    assert!(
        inv_mana.iter().any(|t| t.color == ManaColor::Gold)
            && inv_mana.iter().any(|t| t.color == ManaColor::Blue),
        "Invitee entering cooperative assault turn must receive turn-start Magical Glade (Gold) and \
         Mana Claim Sustained (Blue) mana tokens; got pure_mana={inv_mana:?}"
    );
}

#[test]
fn bug_coop_invitee_center_skill_wiped_immediately_on_skipped_slot_both_initiatives() {
    let city_pos = HexCoord::new(2, 0);

    for proposer_idx in [0usize, 1usize] {
        let invitee_idx = 1 - proposer_idx;
        let (mut state, mut undo) =
            setup_2p_coop_city([Hero::Norowas, Hero::Norowas], proposer_idx, city_pos);
        // Disable dummy so we directly test proposer -> skipped invitee -> proposer transition.
        state.dummy_player = None;
        let prop_id = state.players[proposer_idx].id.clone();
        let inv_id = state.players[invitee_idx].id.clone();
        state.turn_order = vec![prop_id.clone(), inv_id.clone()];
        state.current_player_index = 0;

        state.players[invitee_idx]
            .skills
            .push(SkillId::from(SKILL_NOROWAS_PRAYER_OF_WEATHER));

        propose_and_accept_coop(&mut state, &mut undo, proposer_idx, invitee_idx, city_pos);
        enter_city_and_finish_combat(&mut state, &mut undo, proposer_idx, city_pos);

        // During invitee's cooperative assault Pre-Move, invitee activates Prayer of Weather (placed in center).
        apply_ok(
            &mut state,
            &mut undo,
            invitee_idx,
            &LegalAction::UseSkill {
                skill_id: SkillId::from(SKILL_NOROWAS_PRAYER_OF_WEATHER),
            },
        );
        assert!(
            state
                .interactive_skill_center
                .iter()
                .any(|p| p.owner_id == inv_id && p.skill_id.as_str() == SKILL_NOROWAS_PRAYER_OF_WEATHER),
            "Prayer of Weather should be in interactive_skill_center"
        );

        // Invitee finishes combat, then both players finish Step 8.
        enter_city_and_finish_combat(&mut state, &mut undo, invitee_idx, city_pos);
        apply_ok(&mut state, &mut undo, proposer_idx, &LegalAction::EndTurn);
        apply_ok(&mut state, &mut undo, invitee_idx, &LegalAction::EndTurn);

        // Turn advances past invitee's skipped Round Order token back to proposer.
        // Invitee's Prayer of Weather placed during the assault MUST survive so proposer can return it!
        assert_eq!(state.turn_order[state.current_player_index as usize], prop_id);
        let prop_menu = enumerate_legal_actions_with_undo(&state, proposer_idx, &undo).actions;
        assert!(
            prop_menu.contains(&LegalAction::ReturnInteractiveSkill {
                skill_id: SkillId::from(SKILL_NOROWAS_PRAYER_OF_WEATHER),
            }),
            "Initiative proposer={proposer_idx}: invitee's Prayer of Weather placed during cooperative assault \
             was wiped immediately on the skipped Round Order slot before proposer ever got a turn; \
             center={:?}",
            state.interactive_skill_center
        );
    }
}

#[test]
fn bug_natures_vengeance_return_offered_to_non_active_seat_in_coop_combat_burns_token() {
    let city_pos = HexCoord::new(2, 0);

    for proposer_idx in [0usize, 1usize] {
        let invitee_idx = 1 - proposer_idx;
        let (mut state, mut undo) =
            setup_2p_coop_city([Hero::Braevalar, Hero::Tovak], proposer_idx, city_pos);
        state.players[proposer_idx]
            .skills
            .push(SkillId::from(SKILL_BRAEVALAR_NATURES_VENGEANCE));

        propose_and_accept_coop(&mut state, &mut undo, proposer_idx, invitee_idx, city_pos);
        // Proposer enters city combat.
        gain_move_for_city_entry(&mut state, &mut undo, proposer_idx);
        apply_ok(
            &mut state,
            &mut undo,
            proposer_idx,
            &LegalAction::Move {
                target: city_pos,
                cost: 2,
            },
        );
        assert!(state.combat.is_some());

        // Proposer uses Nature's Vengeance during proposer's combat -> places in center.
        apply_ok(
            &mut state,
            &mut undo,
            proposer_idx,
            &LegalAction::UseSkill {
                skill_id: SkillId::from(SKILL_BRAEVALAR_NATURES_VENGEANCE),
            },
        );
        assert_eq!(state.interactive_skill_center.len(), 1);

        // Waiting invitee (NOT fighting yet!) must NOT be offered ReturnInteractiveSkill(NaturesVengeance).
        let return_nv = LegalAction::ReturnInteractiveSkill {
            skill_id: SkillId::from(SKILL_BRAEVALAR_NATURES_VENGEANCE),
        };
        let inv_menu = enumerate_legal_actions_with_undo(&state, invitee_idx, &undo).actions;
        if inv_menu.contains(&return_nv) {
            // Execute the offered legal action to prove it burns the center token for zero effect!
            let mods_before = state.active_modifiers.len();
            apply_ok(&mut state, &mut undo, invitee_idx, &return_nv);
            panic!(
                "Initiative proposer={proposer_idx}: non-active waiting seat {invitee_idx} was offered and \
                 executed ReturnInteractiveSkill(NaturesVengeance) during proposer's coop combat, burning \
                 center token (remaining center={}) with zero modifiers added (mods {} -> {})!",
                state.interactive_skill_center.len(),
                mods_before,
                state.active_modifiers.len()
            );
        }
    }
}

#[test]
fn bug_natures_vengeance_return_hands_enemy_choice_to_bystander_in_3p_normal_combat() {
    let mut state = create_multiplayer_game(
        42,
        &[Hero::Braevalar, Hero::Arythea, Hero::Tovak],
        full_cooperation_3p(),
        SCENARIO_FULL_COOPERATION_3P,
    );
    let mut undo = UndoStack::new();
    state.round_phase = RoundPhase::PlayerTurns;
    state.turn_order = vec![
        state.players[0].id.clone(),
        state.players[1].id.clone(),
        state.players[2].id.clone(),
    ];
    // Seat 1 (Arythea) is the active fighter in a 2-enemy normal combat; Seat 0 placed Nature's Vengeance in center.
    state.current_player_index = 1;
    state.interactive_skill_center.push(mk_types::state::InteractiveSkillPlacement {
        skill_id: SkillId::from(SKILL_BRAEVALAR_NATURES_VENGEANCE),
        owner_id: state.players[0].id.clone(),
        placement_turn: 1,
        payload: mk_types::state::InteractiveSkillPayload::NaturesVengeance,
    });

    let pos = state.players[1].position.unwrap();
    let entries = vec![
        CombatEnemyEntry::map_token(
            pos,
            EnemyTokenId::from(format_enemy_token_id(ENEMY_DIGGERS, 1)),
            false,
        ),
        CombatEnemyEntry::map_token(
            pos,
            EnemyTokenId::from(format_enemy_token_id(ENEMY_PROWLERS, 1)),
            false,
        ),
    ];
    execute_enter_combat_entries(&mut state, 1, &entries, false, Some(pos), EnterCombatOptions::default())
        .expect("enter combat");
    assert_eq!(state.combat.as_ref().unwrap().phase, CombatPhase::RangedSiege);

    // Seat 2 is a non-fighting bystander! It must NOT be offered ReturnInteractiveSkill(NaturesVengeance).
    let return_nv = LegalAction::ReturnInteractiveSkill {
        skill_id: SkillId::from(SKILL_BRAEVALAR_NATURES_VENGEANCE),
    };
    let seat2_menu = enumerate_legal_actions_with_undo(&state, 2, &undo).actions;
    if seat2_menu.contains(&return_nv) {
        apply_ok(&mut state, &mut undo, 2, &return_nv);
        let seat1_locked_menu = enumerate_legal_actions_with_undo(&state, 1, &undo).actions;
        let seat2_choice_menu = enumerate_legal_actions_with_undo(&state, 2, &undo).actions;
        panic!(
            "Non-fighting bystander seat 2 was offered and executed ReturnInteractiveSkill(NaturesVengeance) \
             during seat 1's normal combat, stealing the NaturesVengeanceTarget pending choice \
             (seat 1 menu={seat1_locked_menu:?}, seat 2 menu={seat2_choice_menu:?})!"
        );
    }
}

#[test]
fn bug_coop_pre_move_omits_mana_search_and_activate_tactic() {
    let city_pos = HexCoord::new(2, 0);
    let (mut state, mut undo) = setup_2p_coop_city([Hero::Arythea, Hero::Tovak], 0, city_pos);

    // Give seat 0 Mana Search (Day) and seat 1 Midnight Meditation (Night).
    state.players[0].selected_tactic = Some(TacticId::from(TACTIC_MANA_SEARCH));
    state.players[0].flags.remove(PlayerFlags::TACTIC_FLIPPED);
    state.players[1].selected_tactic = Some(TacticId::from(TACTIC_MIDNIGHT_MEDITATION));
    state.players[1].flags.remove(PlayerFlags::TACTIC_FLIPPED);

    propose_and_accept_coop(&mut state, &mut undo, 0, 1, city_pos);

    let seat0_pre_move = enumerate_legal_actions_with_undo(&state, 0, &undo).actions;
    assert!(
        seat0_pre_move.contains(&LegalAction::InitiateManaSearch),
        "Cooperative city assault Pre-Move must allow Mana Search (Rulebook §6b & Volkare Coop parity); \
         got actions={seat0_pre_move:?}"
    );
}

#[test]
fn bug_coop_proposer_blocked_from_move_cards_in_pre_move_while_invitee_allowed() {
    let city_pos = HexCoord::new(2, 0);
    let (mut state, mut undo) = setup_2p_coop_city([Hero::Arythea, Hero::Tovak], 0, city_pos);

    propose_and_accept_coop(&mut state, &mut undo, 0, 1, city_pos);

    // Control check: invitee (once proposer finishes) WILL be allowed PlayCardBasic(March) because
    // execute_agreement only sets HAS_TAKEN_ACTION_THIS_TURN on the proposer.
    let mut ctrl = state.clone();
    let mut ctrl_undo = UndoStack::new();
    enter_city_and_finish_combat(&mut ctrl, &mut ctrl_undo, 0, city_pos);
    let invitee_pre_move = enumerate_legal_actions_with_undo(&ctrl, 1, &ctrl_undo).actions;
    assert!(
        invitee_pre_move.contains(&LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_MARCH),
        }),
        "Control: invitee IS allowed PlayCardBasic(March) in Pre-Move"
    );

    // Failing check: proposer MUST also be allowed PlayCardBasic(March) in Pre-Move to pay the 2-Move city entry!
    let proposer_pre_move = enumerate_legal_actions_with_undo(&state, 0, &undo).actions;
    assert!(
        proposer_pre_move.contains(&LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_MARCH),
        }),
        "Proposer in cooperative assault Pre-Move is blocked from playing Move-only cards (March) \
         because execute_agreement sets HAS_TAKEN_ACTION_THIS_TURN while cards.rs:148-155 only exempts \
         in_maze_entry; proposer Pre-Move actions={proposer_pre_move:?}"
    );
}
