use std::collections::BTreeSet;

use mk_data::cards::{
    CARD_BLOOD_RITUAL, CARD_DODGE_AND_WEAVE, CARD_MARCH, CARD_RAGE, CARD_STAMINA, CARD_SWIFTNESS,
    CARD_WOLFHAWK_SWIFT_REFLEXES,
};
use mk_data::enemies::{ENEMY_GOLEMS, ENEMY_GUARDSMEN, ENEMY_HYDRA, ENEMY_ORC_SKIRMISHERS};
use mk_data::enemy_piles::format_enemy_token_id;
use mk_data::ruins_tokens::{all_ruins_token_ids, get_ruins_token, RuinsTokenDef};
use mk_data::scenarios::{
    first_reconnaissance_2p, full_cooperation_2p, SCENARIO_FIRST_RECONNAISSANCE_2P,
    SCENARIO_FULL_COOPERATION_2P,
};
use mk_data::tactics::{TACTIC_EARLY_BIRD, TACTIC_GREAT_START, TACTIC_PREPARATION};
use mk_engine::action_pipeline::apply_checked_action;
use mk_engine::choice_description::{
    describe_pending_choice_option_semantics, ChoiceResolutionOptionSemantics,
    PendingChoiceOptionSemantics,
};
use mk_engine::client_state::to_client_state;
use mk_engine::combat::{execute_enter_combat_entries, CombatEnemyEntry, EnterCombatOptions};
use mk_engine::determinize::determinize_state;
use mk_engine::legal_actions::{
    enumerate_legal_actions, enumerate_legal_actions_with_undo, interactive_player_id,
};
use mk_engine::setup::{create_multiplayer_game, place_initial_tiles};
use mk_engine::undo::UndoStack;
use mk_types::enums::{
    BasicManaColor, CombatPhase, EnemyColor, Hero, ManaColor, RoundPhase, SiteType, Terrain,
    TileId, TimeOfDay,
};
use mk_types::hex::HexCoord;
use mk_types::ids::{CardId, EnemyTokenId, TacticId};
use mk_types::legal_action::LegalAction;
use mk_types::rng::RngState;
use mk_types::state::{
    GameState, HexEnemy, HexState, InteractiveCombatRevealStatus, PlayerFlags, RuinsToken, Site,
};

fn checked(state: &mut GameState, undo: &mut UndoStack, player_idx: usize, action: &LegalAction) {
    let epoch = state.action_epoch;
    apply_checked_action(state, undo, player_idx, action, epoch)
        .unwrap_or_else(|err| panic!("checked action {action:?} failed: {err:?}"));
}

fn find_move_action(state: &GameState, player_idx: usize, target: HexCoord) -> LegalAction {
    enumerate_legal_actions(state, player_idx)
        .actions
        .into_iter()
        .find(|a| matches!(a, LegalAction::Move { target: t, .. } if *t == target))
        .unwrap_or_else(|| panic!("expected Move action to {target:?}"))
}

fn setup_2p_interactive_combat(
    seed: u32,
    enemy_id: &str,
    p0_hand: Vec<CardId>,
    p0_white_crystals: u8,
) -> (GameState, UndoStack) {
    let mut cfg = first_reconnaissance_2p();
    cfg.interactive_combat_enabled = true;
    let mut state = create_multiplayer_game(
        seed,
        &[Hero::Wolfhawk, Hero::Tovak],
        cfg,
        SCENARIO_FIRST_RECONNAISSANCE_2P,
    );
    place_initial_tiles(&mut state);
    state.round_phase = RoundPhase::PlayerTurns;
    state.current_player_index = 0;
    state.players[0].selected_tactic = Some(TacticId::from(TACTIC_EARLY_BIRD));
    state.players[1].selected_tactic = Some(TacticId::from(TACTIC_GREAT_START));
    state.turn_order = vec![state.players[0].id.clone(), state.players[1].id.clone()];
    state.players[0].hand = p0_hand;
    state.players[0].crystals.white = p0_white_crystals;
    state.source.dice.clear();

    let token_id = EnemyTokenId::from(format_enemy_token_id(enemy_id, 1));
    execute_enter_combat_entries(
        &mut state,
        0,
        &[CombatEnemyEntry::encounter_only(token_id, false)],
        false,
        None,
        EnterCombatOptions::default(),
    )
    .expect("enter single-enemy interactive combat");

    (state, UndoStack::new())
}

fn choose_hidden_die(
    base: &GameState,
    color: ManaColor,
) -> (GameState, UndoStack) {
    let mut state = base.clone();
    let mut undo = UndoStack::new();
    checked(
        &mut state,
        &mut undo,
        1,
        &LegalAction::SelectInteractiveCombatColor { color },
    );
    let ic = state
        .combat
        .as_ref()
        .and_then(|c| c.interactive_combat.as_ref())
        .expect("interactive combat active");
    assert_eq!(
        ic.reveal_status,
        InteractiveCombatRevealStatus::RuledOutWhite,
        "non-White die must remain hidden (RuledOutWhite) during RangedSiege"
    );
    (state, undo)
}

fn make_plain_hex(coord: HexCoord, site: Option<Site>) -> HexState {
    HexState {
        coord,
        terrain: Terrain::Plains,
        tile_id: TileId::StartingA,
        site,
        rampaging_enemies: Default::default(),
        enemies: Default::default(),
        ruins_token: None,
        shield_tokens: Vec::new(),
    }
}

/// Control 1: Swapping face-down deck cards and face-down Night Ruins tokens does not alter
/// `to_client_state` or `enumerate_legal_actions_with_undo`. Stepping onto the Ruins reveals it,
/// diverges visible state, and sets an UndoStack checkpoint. Explicit look-ahead (`Preparation`)
/// exposes the owner's `deck_snapshot` only to the owner and keeps it hidden from opponents.
#[test]
fn control_face_down_deck_ruins_invariance_reveal_checkpoint_and_preparation() {
    let mut state_a = create_multiplayer_game(
        101,
        &[Hero::Tovak, Hero::Arythea],
        first_reconnaissance_2p(),
        SCENARIO_FIRST_RECONNAISSANCE_2P,
    );
    state_a.round_phase = RoundPhase::PlayerTurns;
    state_a.time_of_day = TimeOfDay::Night;
    state_a.current_player_index = 0;
    state_a.players[0].selected_tactic = Some(TacticId::from(TACTIC_EARLY_BIRD));
    state_a.players[1].selected_tactic = Some(TacticId::from(TACTIC_GREAT_START));
    state_a.turn_order = vec![state_a.players[0].id.clone(), state_a.players[1].id.clone()];

    let origin = HexCoord::new(0, 0);
    let ruins_coord = HexCoord::new(1, 0);
    state_a.map.hexes.clear();
    state_a
        .map
        .hexes
        .insert(origin.key(), make_plain_hex(origin, None));
    let mut ruins_hex = make_plain_hex(
        ruins_coord,
        Some(Site {
            site_type: SiteType::AncientRuins,
            owner: None,
            is_conquered: false,
            is_burned: false,
            is_secret: false,
            city_color: None,
            mine_color: None,
            deep_mine_colors: None,
        }),
    );

    let all_ruins = all_ruins_token_ids();
    let altar_id = all_ruins
        .iter()
        .find(|id| matches!(get_ruins_token(id.as_str()), Some(RuinsTokenDef::Altar(_))))
        .expect("altar ruins token")
        .clone();
    let enemy_ruins_id = all_ruins
        .iter()
        .find(|id| matches!(get_ruins_token(id.as_str()), Some(RuinsTokenDef::Enemy(_))))
        .expect("enemy ruins token")
        .clone();

    ruins_hex.ruins_token = Some(RuinsToken {
        token_id: altar_id.clone(),
        is_revealed: false,
    });
    state_a.map.hexes.insert(ruins_coord.key(), ruins_hex);
    state_a.players[0].position = Some(origin);
    state_a.players[1].position = Some(origin);
    state_a.players[0].hand = vec![CardId::from(CARD_MARCH)];
    state_a.players[0].deck = vec![CardId::from(CARD_RAGE), CardId::from(CARD_STAMINA)];
    state_a.players[0].move_points = 4;

    // Twin B swaps BOTH face-down deck order AND the face-down Ruins token (Altar -> Enemy).
    let mut state_b = state_a.clone();
    state_b.players[0].deck.swap(0, 1);
    state_b
        .map
        .hexes
        .get_mut(&ruins_coord.key())
        .unwrap()
        .ruins_token = Some(RuinsToken {
        token_id: enemy_ruins_id.clone(),
        is_revealed: false,
    });

    let p0_id = state_a.players[0].id.clone();
    let mut undo_a = UndoStack::new();
    let mut undo_b = UndoStack::new();

    // Before reveal: visible state and legal actions are identical.
    assert_eq!(
        to_client_state(&state_a, &p0_id),
        to_client_state(&state_b, &p0_id),
        "face-down deck & ruins swap must not alter P0 client state"
    );
    assert_eq!(
        enumerate_legal_actions_with_undo(&state_a, 0, &undo_a).actions,
        enumerate_legal_actions_with_undo(&state_b, 0, &undo_b).actions,
        "face-down deck & ruins swap must not alter P0 legal actions"
    );

    // Real reveal: Move onto the Ruins hex via checked play.
    let move_a = find_move_action(&state_a, 0, ruins_coord);
    let move_b = find_move_action(&state_b, 0, ruins_coord);
    checked(&mut state_a, &mut undo_a, 0, &move_a);
    checked(&mut state_b, &mut undo_b, 0, &move_b);

    assert!(
        state_a.map.hexes[&ruins_coord.key()]
            .ruins_token
            .as_ref()
            .unwrap()
            .is_revealed
    );
    assert!(
        state_b.map.hexes[&ruins_coord.key()]
            .ruins_token
            .as_ref()
            .unwrap()
            .is_revealed
    );
    assert_ne!(
        to_client_state(&state_a, &p0_id),
        to_client_state(&state_b, &p0_id),
        "real Ruins reveal must diverge client state"
    );
    assert!(
        !undo_a.can_undo() && !undo_b.can_undo(),
        "revealing a face-down Ruins token must set an UndoStack checkpoint"
    );

    // Explicit look-ahead exception: Preparation (Night tactic) exposes deck_snapshot to owner only.
    let mut prep_state = create_multiplayer_game(
        102,
        &[Hero::Tovak, Hero::Arythea],
        first_reconnaissance_2p(),
        SCENARIO_FIRST_RECONNAISSANCE_2P,
    );
    place_initial_tiles(&mut prep_state);
    prep_state.time_of_day = TimeOfDay::Night;
    prep_state.available_tactics = vec![TacticId::from(TACTIC_PREPARATION)];
    let selector_id = interactive_player_id(&prep_state)
        .expect("interactive tactic selector")
        .clone();
    let selector_idx = prep_state
        .players
        .iter()
        .position(|p| p.id == selector_id)
        .unwrap();
    let other_id = prep_state.players[1 - selector_idx].id.clone();
    prep_state.players[selector_idx].deck =
        vec![CardId::from(CARD_RAGE), CardId::from(CARD_SWIFTNESS)];
    let mut prep_undo = UndoStack::new();
    checked(
        &mut prep_state,
        &mut prep_undo,
        selector_idx,
        &LegalAction::SelectTactic {
            tactic_id: TacticId::from(TACTIC_PREPARATION),
        },
    );
    let self_view = to_client_state(&prep_state, &selector_id);
    let opp_view = to_client_state(&prep_state, &other_id);
    let self_pending = self_view.players[selector_idx]
        .pending
        .as_ref()
        .expect("Preparation pending");
    let opp_pending = opp_view.players[selector_idx]
        .pending
        .as_ref()
        .expect("Preparation pending");
    assert_eq!(self_pending.card_ids, prep_state.players[selector_idx].deck);
    assert!(
        opp_pending.card_ids.is_empty(),
        "opponent must not see Preparation deck_snapshot"
    );
}

/// Control 2: Cooperative City Assault at Night hides face-down garrison tokens across both
/// players, determinizes cleanly without breaking forward city entry, and reveals + checkpoints
/// when the first participant enters the city.
#[test]
fn control_coop_city_assault_hidden_garrison_invariance_determinize_and_reveal_checkpoint() {
    let mut state_a = create_multiplayer_game(
        202,
        &[Hero::Norowas, Hero::Tovak],
        full_cooperation_2p(),
        SCENARIO_FULL_COOPERATION_2P,
    );
    state_a.round_phase = RoundPhase::PlayerTurns;
    state_a.time_of_day = TimeOfDay::Night;
    state_a.current_player_index = 0;
    state_a.dummy_player = None;
    state_a.dummy_player_tactic = None;
    state_a.players[0].selected_tactic = Some(TacticId::from(TACTIC_EARLY_BIRD));
    state_a.players[1].selected_tactic = Some(TacticId::from(TACTIC_GREAT_START));
    state_a.turn_order = vec![state_a.players[0].id.clone(), state_a.players[1].id.clone()];

    let p0_pos = HexCoord::new(0, 0);
    let city_pos = HexCoord::new(1, 0);
    let p1_pos = HexCoord::new(2, 0);
    state_a.map.walls.clear();
    state_a.map.hexes.clear();
    state_a.map.hexes.insert(p0_pos.key(), make_plain_hex(p0_pos, None));
    state_a.map.hexes.insert(p1_pos.key(), make_plain_hex(p1_pos, None));
    let mut city_hex = make_plain_hex(
        city_pos,
        Some(Site {
            site_type: SiteType::City,
            owner: None,
            is_conquered: false,
            is_burned: false,
            is_secret: false,
            city_color: Some(BasicManaColor::Blue),
            mine_color: None,
            deep_mine_colors: None,
        }),
    );
    let tok_a = EnemyTokenId::from(format_enemy_token_id(ENEMY_GUARDSMEN, 1));
    let tok_b = EnemyTokenId::from(format_enemy_token_id(ENEMY_GOLEMS, 1));
    city_hex.enemies.push(HexEnemy {
        token_id: tok_a.clone(),
        color: EnemyColor::Gray,
        is_revealed: false,
    });
    city_hex.enemies.push(HexEnemy {
        token_id: tok_b.clone(),
        color: EnemyColor::Gray,
        is_revealed: false,
    });
    state_a.map.hexes.insert(city_pos.key(), city_hex);
    state_a.players[0].position = Some(p0_pos);
    state_a.players[1].position = Some(p1_pos);
    state_a.players[0].hand = vec![CardId::from(CARD_MARCH)];
    state_a.players[1].hand = vec![CardId::from(CARD_MARCH)];
    state_a.players[0].move_points = 4;
    state_a.players[1].move_points = 4;
    state_a.players[0].flags = PlayerFlags::empty();
    state_a.players[1].flags = PlayerFlags::empty();

    let mut undo_a = UndoStack::new();
    checked(
        &mut state_a,
        &mut undo_a,
        0,
        &LegalAction::ProposeCooperativeAssault {
            hex_coord: city_pos,
            invited_player_idxs: vec![1],
            distribution: vec![(0, 1), (1, 1)],
        },
    );
    checked(
        &mut state_a,
        &mut undo_a,
        1,
        &LegalAction::RespondToCooperativeProposal { accept: true },
    );

    // Swap which face-down Gray defender was secretly dealt to P0 vs P1.
    let mut state_b = state_a.clone();
    let coop_b = state_b.cooperative_assault.as_mut().expect("coop active");
    let p0_assigned = coop_b.participants[0].assigned_garrison_tokens.clone();
    let p1_assigned = coop_b.participants[1].assigned_garrison_tokens.clone();
    assert_ne!(p0_assigned, p1_assigned);
    coop_b.participants[0].assigned_garrison_tokens = p1_assigned;
    coop_b.participants[1].assigned_garrison_tokens = p0_assigned;

    let p0_id = state_a.players[0].id.clone();
    let p1_id = state_a.players[1].id.clone();
    let undo_b = UndoStack::new();

    assert_eq!(to_client_state(&state_a, &p0_id), to_client_state(&state_b, &p0_id));
    assert_eq!(to_client_state(&state_a, &p1_id), to_client_state(&state_b, &p1_id));
    assert_eq!(
        enumerate_legal_actions_with_undo(&state_a, 0, &undo_a).actions,
        enumerate_legal_actions_with_undo(&state_b, 0, &undo_b).actions
    );

    // Determinization preserves P0 client view, legal actions, and valid city entry.
    let orig_client = to_client_state(&state_a, &p0_id);
    let orig_legal = enumerate_legal_actions(&state_a, 0).actions;
    for seed in 1..=12u32 {
        let mut rng = RngState::new(seed * 97);
        let mut det = determinize_state(&state_a, 0, &mut rng);
        assert_eq!(to_client_state(&det, &p0_id), orig_client);
        assert_eq!(enumerate_legal_actions(&det, 0).actions, orig_legal);
        let mut det_undo = UndoStack::new();
        let det_move = find_move_action(&det, 0, city_pos);
        checked(&mut det, &mut det_undo, 0, &det_move);
        assert!(det.combat.is_some());
        assert!(!det_undo.can_undo(), "city entry reveal must checkpoint undo");
    }

    // Real city entry diverges client state between the two hidden assignments and checkpoints.
    let mut undo_b = UndoStack::new();
    let enter_a = find_move_action(&state_a, 0, city_pos);
    let enter_b = find_move_action(&state_b, 0, city_pos);
    checked(&mut state_a, &mut undo_a, 0, &enter_a);
    checked(&mut state_b, &mut undo_b, 0, &enter_b);
    assert_ne!(to_client_state(&state_a, &p0_id), to_client_state(&state_b, &p0_id));
    assert!(!undo_a.can_undo() && !undo_b.can_undo());
}

/// Control 3: In Interactive Combat during `RangedSiege`, swapping two non-White, non-Red
/// hidden dice (`Blue` vs `Green`, both `RuledOutWhite`) keeps client state, legal actions,
/// and `Dodge and Weave` choice options/semantics identical while remaining undoable.
/// Advancing `RangedSiege -> Block` with `Red` selected performs the real reveal, diverges
/// visible client state, and sets an UndoStack checkpoint.
#[test]
fn control_interactive_combat_non_red_hidden_dice_invariance_and_block_reveal_checkpoint() {
    let (base, _) = setup_2p_interactive_combat(
        303,
        ENEMY_HYDRA,
        vec![CardId::from(CARD_DODGE_AND_WEAVE)],
        0,
    );
    let p0_id = base.players[0].id.clone();

    let (mut blue, mut undo_blue) = choose_hidden_die(&base, ManaColor::Blue);
    let (mut green, mut undo_green) = choose_hidden_die(&base, ManaColor::Green);

    assert_eq!(to_client_state(&blue, &p0_id), to_client_state(&green, &p0_id));
    assert_eq!(
        enumerate_legal_actions_with_undo(&blue, 0, &undo_blue).actions,
        enumerate_legal_actions_with_undo(&green, 0, &undo_green).actions
    );

    let play_dodge = LegalAction::PlayCardBasic {
        hand_index: 0,
        card_id: CardId::from(CARD_DODGE_AND_WEAVE),
    };
    checked(&mut blue, &mut undo_blue, 0, &play_dodge);
    checked(&mut green, &mut undo_green, 0, &play_dodge);
    assert!(undo_blue.can_undo() && undo_green.can_undo());
    assert_eq!(to_client_state(&blue, &p0_id), to_client_state(&green, &p0_id));
    assert_eq!(
        format!(
            "{:?}",
            describe_pending_choice_option_semantics(
                blue.players[0].pending.active.as_ref().unwrap(),
                &blue,
                0,
                0,
            )
        ),
        format!(
            "{:?}",
            describe_pending_choice_option_semantics(
                green.players[0].pending.active.as_ref().unwrap(),
                &green,
                0,
                0,
            )
        )
    );

    // Real Block-phase reveal: advancing RangedSiege -> Block reveals Red and checkpoints undo.
    let (mut red, mut undo_red) = choose_hidden_die(&base, ManaColor::Red);
    let (mut blue_for_block, mut undo_blue_block) = choose_hidden_die(&base, ManaColor::Blue);
    checked(&mut red, &mut undo_red, 0, &LegalAction::EndCombatPhase);
    checked(&mut blue_for_block, &mut undo_blue_block, 0, &LegalAction::EndCombatPhase);

    assert_eq!(red.combat.as_ref().unwrap().phase, CombatPhase::Block);
    assert_eq!(
        red.combat.as_ref().unwrap().interactive_combat.as_ref().unwrap().reveal_status,
        InteractiveCombatRevealStatus::Revealed
    );
    assert_ne!(
        to_client_state(&red, &p0_id),
        to_client_state(&blue_for_block, &p0_id),
        "Block-phase reveal of Red must visibly diverge client state"
    );
    assert!(
        !undo_red.can_undo() && !undo_blue_block.can_undo(),
        "RangedSiege -> Block interactive-combat reveal must set an UndoStack checkpoint"
    );
}

/// Bug 1a (Choice Semantics + Reversible Undo Peek):
/// During `RangedSiege` of Interactive Combat, a non-White overseer die (`Blue` vs `Red`) is
/// still face-down (`RuledOutWhite`). Because `interactive_combat_attack_bonus` fails to check
/// `ic.reveal_status == Revealed`, playing `Dodge and Weave` (Basic) against a multi-attack enemy
/// (`Hydra`, 3× 2 Ice) leaks the hidden `Red` die into `describe_pending_choice_option_semantics`
/// (`damage: Some(3)` instead of `Some(2)`) BEFORE Block-phase reveal, AND stays undoable
/// (`undo.can_undo() == true`).
#[test]
fn bug_interactive_combat_red_die_leaks_to_choice_semantics_and_undo_peek_via_dodge_and_weave() {
    let (base, _) = setup_2p_interactive_combat(
        404,
        ENEMY_HYDRA,
        vec![CardId::from(CARD_DODGE_AND_WEAVE)],
        0,
    );

    let (mut blue, mut undo_blue) = choose_hidden_die(&base, ManaColor::Blue);
    let (mut red, mut undo_red) = choose_hidden_die(&base, ManaColor::Red);

    let play_dodge = LegalAction::PlayCardBasic {
        hand_index: 0,
        card_id: CardId::from(CARD_DODGE_AND_WEAVE),
    };
    checked(&mut blue, &mut undo_blue, 0, &play_dodge);
    checked(&mut red, &mut undo_red, 0, &play_dodge);

    assert!(
        undo_blue.can_undo() && undo_red.can_undo(),
        "PlayCardBasic(Dodge and Weave) stays undoable"
    );

    let sem_blue = describe_pending_choice_option_semantics(
        blue.players[0].pending.active.as_ref().unwrap(),
        &blue,
        0,
        0,
    );
    let sem_red = describe_pending_choice_option_semantics(
        red.players[0].pending.active.as_ref().unwrap(),
        &red,
        0,
        0,
    );
    assert!(matches!(
        sem_blue,
        Some(PendingChoiceOptionSemantics::ChoiceResolution(
            ChoiceResolutionOptionSemantics::DodgeAndWeaveTarget { damage: Some(2), .. }
        ))
    ));
    assert_eq!(
        format!("{sem_blue:?}"),
        format!("{sem_red:?}"),
        "hidden Red die must not leak +1 attack damage into Dodge and Weave choice semantics during RangedSiege"
    );
}

/// Bug 1b (Visible Client Pending + Branching + Reversible Undo Peek):
/// Against `Orc Skirmishers` (`1 Physical, 1 Physical`) in `RangedSiege`, Wolfhawk plays her
/// starting `Swift Reflexes` Basic (`-1` on attack 0) and then plays `Dodge and Weave` Basic:
/// - Under hidden `Blue` (`RuledOutWhite`): only 1 attack has damage > 0 → `Dodge and Weave`
///   auto-resolves (`pending == None`).
/// - Under hidden `Red` (`RuledOutWhite`): attack 0 leaks `+1` (`1 > 0`) → `Dodge and Weave`
///   pauses in `DodgeAndWeaveAttackTarget` (`pending == Some(...)`, offering 2 `ResolveChoice`
///   actions in `ClientGameState` and `enumerate_legal_actions_with_undo`), AND `undo.can_undo()`
///   remains `true` so the fighter can click `Undo` after peeking!
#[test]
fn bug_interactive_combat_red_die_leaks_via_dodge_and_weave_branching_and_undo() {
    let (base_skirm, _) = setup_2p_interactive_combat(
        505,
        ENEMY_ORC_SKIRMISHERS,
        vec![
            CardId::from(CARD_WOLFHAWK_SWIFT_REFLEXES),
            CardId::from(CARD_DODGE_AND_WEAVE),
        ],
        0,
    );
    let p0_id = base_skirm.players[0].id.clone();
    let (mut skirm_blue, mut undo_skirm_blue) = choose_hidden_die(&base_skirm, ManaColor::Blue);
    let (mut skirm_red, mut undo_skirm_red) = choose_hidden_die(&base_skirm, ManaColor::Red);

    for (state, undo) in [
        (&mut skirm_blue, &mut undo_skirm_blue),
        (&mut skirm_red, &mut undo_skirm_red),
    ] {
        checked(
            state,
            undo,
            0,
            &LegalAction::PlayCardBasic {
                hand_index: 0,
                card_id: CardId::from(CARD_WOLFHAWK_SWIFT_REFLEXES),
            },
        );
        checked(state, undo, 0, &LegalAction::ResolveChoice { choice_index: 1 });
        checked(state, undo, 0, &LegalAction::ResolveChoice { choice_index: 0 });
        checked(
            state,
            undo,
            0,
            &LegalAction::PlayCardBasic {
                hand_index: 0,
                card_id: CardId::from(CARD_DODGE_AND_WEAVE),
            },
        );
    }

    assert!(undo_skirm_blue.can_undo() && undo_skirm_red.can_undo());
    assert_eq!(
        to_client_state(&skirm_blue, &p0_id).players[0].pending.is_some(),
        to_client_state(&skirm_red, &p0_id).players[0].pending.is_some(),
        "hidden Red die must not leak into ClientGameState pending presence via Dodge and Weave auto-resolve vs choice branch"
    );
    assert_eq!(
        enumerate_legal_actions_with_undo(&skirm_blue, 0, &undo_skirm_blue).actions,
        enumerate_legal_actions_with_undo(&skirm_red, 0, &undo_skirm_red).actions
    );
}

/// Bug 1c (Pre-Play Legal-Action Oracle):
/// Against `Golems` (`2 Physical`) in `RangedSiege`, after a pre-attack hand wound (`Blood Ritual`
/// Basic) and `Swift Reflexes` Powered (`-2` attack), BEFORE even playing `Dodge and Weave`,
/// `PlayCardBasic(CARD_DODGE_AND_WEAVE)` is absent from `enumerate_legal_actions_with_undo` under
/// hidden `Blue` (`RuledOutWhite`), but present under hidden `Red` (`RuledOutWhite`).
#[test]
fn bug_interactive_combat_red_die_leaks_via_dodge_and_weave_legal_actions_oracle() {
    let (base_golems, _) = setup_2p_interactive_combat(
        506,
        ENEMY_GOLEMS,
        vec![
            CardId::from(CARD_BLOOD_RITUAL),
            CardId::from(CARD_WOLFHAWK_SWIFT_REFLEXES),
            CardId::from(CARD_DODGE_AND_WEAVE),
        ],
        1,
    );
    let (mut golems_blue, mut undo_golems_blue) = choose_hidden_die(&base_golems, ManaColor::Blue);
    let (mut golems_red, mut undo_golems_red) = choose_hidden_die(&base_golems, ManaColor::Red);

    for (state, undo) in [
        (&mut golems_blue, &mut undo_golems_blue),
        (&mut golems_red, &mut undo_golems_red),
    ] {
        checked(
            state,
            undo,
            0,
            &LegalAction::PlayCardBasic {
                hand_index: 0,
                card_id: CardId::from(CARD_BLOOD_RITUAL),
            },
        );
        checked(state, undo, 0, &LegalAction::ResolveChoice { choice_index: 0 });
        let swift_idx = state.players[0]
            .hand
            .iter()
            .position(|c| c.as_str() == CARD_WOLFHAWK_SWIFT_REFLEXES)
            .expect("Swift Reflexes in hand");
        checked(
            state,
            undo,
            0,
            &LegalAction::PlayCardPowered {
                hand_index: swift_idx,
                card_id: CardId::from(CARD_WOLFHAWK_SWIFT_REFLEXES),
                mana_color: Some(BasicManaColor::White),
            },
        );
        checked(state, undo, 0, &LegalAction::ResolveChoice { choice_index: 1 });
    }

    let blue_legal = enumerate_legal_actions_with_undo(&golems_blue, 0, &undo_golems_blue).actions;
    let red_legal = enumerate_legal_actions_with_undo(&golems_red, 0, &undo_golems_red).actions;
    assert_eq!(
        blue_legal, red_legal,
        "hidden Red die must not alter enumerate_legal_actions (PlayCardBasic(Dodge and Weave)) before reveal"
    );
}

/// Bug 1c (`determinize_state` Contract Violation):
/// Under `RuledOutWhite`, `determinize_state(&state, 0, &mut rng)` resamples `selected_color`
/// uniformly across `[Red, Blue, Green, Gold, Black]` while promising identical legal actions
/// for observer P0. When Golems' 2-Physical attack is reduced by `-2` (`Swift Reflexes` Powered)
/// after a pre-attack hand wound (`Blood Ritual` Basic) and P0 holds `Dodge and Weave`,
/// `PlayCardBasic(Dodge and Weave)` is absent under `Green`, but resampling `Green -> Red`
/// makes it legal and breaks `determinize_state`'s legal-action invariance contract!
#[test]
fn bug_interactive_combat_red_die_breaks_determinize_state_legal_action_invariance() {
    let (base, _) = setup_2p_interactive_combat(
        606,
        ENEMY_GOLEMS,
        vec![
            CardId::from(CARD_BLOOD_RITUAL),
            CardId::from(CARD_WOLFHAWK_SWIFT_REFLEXES),
            CardId::from(CARD_DODGE_AND_WEAVE),
        ],
        1,
    );
    let (mut state, mut undo) = choose_hidden_die(&base, ManaColor::Green);
    checked(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_BLOOD_RITUAL),
        },
    );
    checked(&mut state, &mut undo, 0, &LegalAction::ResolveChoice { choice_index: 0 });
    let swift_idx = state.players[0]
        .hand
        .iter()
        .position(|c| c.as_str() == CARD_WOLFHAWK_SWIFT_REFLEXES)
        .expect("Swift Reflexes in hand");
    checked(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardPowered {
            hand_index: swift_idx,
            card_id: CardId::from(CARD_WOLFHAWK_SWIFT_REFLEXES),
            mana_color: Some(BasicManaColor::White),
        },
    );
    checked(&mut state, &mut undo, 0, &LegalAction::ResolveChoice { choice_index: 1 });

    let p0_id = state.players[0].id.clone();
    let orig_client = to_client_state(&state, &p0_id);
    let orig_legal = enumerate_legal_actions(&state, 0).actions;
    assert!(
        !orig_legal.iter().any(|a| matches!(
            a,
            LegalAction::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_DODGE_AND_WEAVE
        )),
        "under hidden Green, Dodge and Weave Basic must not be legal once Golems' attack is zeroed after a pre-attack hand wound"
    );
    let mut seen_colors = BTreeSet::new();

    for seed in 1..=80u32 {
        let mut rng = RngState::new(seed * 199);
        let det = determinize_state(&state, 0, &mut rng);
        let color = det
            .combat
            .as_ref()
            .unwrap()
            .interactive_combat
            .as_ref()
            .unwrap()
            .selected_color
            .unwrap();
        seen_colors.insert(color);
        assert_eq!(to_client_state(&det, &p0_id), orig_client);
        assert_eq!(
            enumerate_legal_actions(&det, 0).actions,
            orig_legal,
            "determinize_state resampled hidden die to {color:?} and altered P0's legal actions!"
        );
    }
    assert_eq!(seen_colors.len(), 5);
}
