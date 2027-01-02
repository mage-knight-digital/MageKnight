use mk_data::cards::{
    CARD_BLOOD_RITUAL, CARD_DODGE_AND_WEAVE, CARD_RAGE, CARD_SWIFTNESS,
    CARD_WOLFHAWK_SWIFT_REFLEXES,
};
use mk_data::enemies::{
    get_enemy, ENEMY_BLOOD_DEMON, ENEMY_GOLEMS, ENEMY_HYDRA, ENEMY_ORC_SKIRMISHERS,
    ENEMY_ORC_SUMMONERS, ENEMY_PROWLERS,
};
use mk_data::enemy_piles::format_enemy_token_id;
use mk_data::scenarios::{
    first_reconnaissance_2p, first_reconnaissance_3p, SCENARIO_FIRST_RECONNAISSANCE_2P,
    SCENARIO_FIRST_RECONNAISSANCE_3P,
};
use mk_data::tactics::{TACTIC_EARLY_BIRD, TACTIC_GREAT_START, TACTIC_PLANNING};
use mk_engine::action_pipeline::{apply_checked_action, apply_legal_action, ApplyResult};
use mk_engine::choice_description::{
    describe_pending_choice_option_semantics, ChoiceResolutionOptionSemantics,
    PendingChoiceOptionSemantics,
};
use mk_engine::client_state::to_client_state;
use mk_engine::combat::{
    execute_enter_combat_entries, execute_enter_volkare_combat, resolve_interactive_combat_overseer,
    CombatEnemyEntry, EnterCombatOptions, VolkareCombatOptions,
};
use mk_engine::combat_resolution::{effective_enemy_attack, enemy_definition};
use mk_engine::determinize::determinize_state;
use mk_engine::dummy_player::DUMMY_PLAYER_ID;
use mk_engine::legal_actions::{
    enumerate_legal_actions, enumerate_legal_actions_with_undo, interactive_player_id,
};
use mk_engine::setup::{create_multiplayer_game, place_initial_tiles};
use mk_engine::undo::UndoStack;
use mk_types::effect::CardEffect;
use mk_types::enums::{
    BasicManaColor, CombatContext, CombatPhase, EnemyColor, Hero, ManaColor, RoundPhase, SiteType,
    ALL_MANA_COLORS,
};
use mk_types::events::GameEvent;
use mk_types::hex::HexCoord;
use mk_types::ids::{
    CardId, CombatInstanceId, EnemyId, EnemyTokenId, ModifierId, PlayerId, TacticId,
};
use mk_types::legal_action::LegalAction;
use mk_types::modifier::{
    ActiveModifier, ModifierDuration, ModifierEffect, ModifierScope, ModifierSource,
};
use mk_types::pending::{ActivePending, ChoiceResolution};
use mk_types::rng::RngState;
use mk_types::state::{
    CombatEnemyOrigin, GameState, HexEnemy, InteractiveCombatRevealStatus, ManaToken, Site,
    VolkareArmyState, VolkareMovementMode, VolkareState, VOLKARE_ACTOR_ID,
};

fn apply(
    state: &mut GameState,
    undo: &mut UndoStack,
    player_idx: usize,
    action: &LegalAction,
) -> ApplyResult {
    let epoch = state.action_epoch;
    apply_legal_action(state, undo, player_idx, action, epoch)
        .unwrap_or_else(|e| panic!("action {action:?} failed: {e:?}"))
}

fn declare_and_resolve_siege(
    state: &mut GameState,
    undo: &mut UndoStack,
    player_idx: usize,
    target_idx: usize,
    damage: u32,
) -> Vec<GameEvent> {
    state.players[player_idx].combat_accumulator.attack.siege = damage;
    state.players[player_idx]
        .combat_accumulator
        .attack
        .siege_elements
        .physical = damage;
    let mut events = apply(
        state,
        undo,
        player_idx,
        &LegalAction::SubsetSelect { index: target_idx },
    )
    .events;
    if state.players[player_idx].pending.active.is_some() {
        events.extend(apply(state, undo, player_idx, &LegalAction::SubsetConfirm).events);
    }
    events.extend(apply(state, undo, player_idx, &LegalAction::ResolveAttack).events);
    events
}

fn setup_2p_interactive(seed: u32) -> GameState {
    let mut cfg = first_reconnaissance_2p();
    cfg.interactive_combat_enabled = true;
    let mut state = create_multiplayer_game(
        seed,
        &[Hero::Tovak, Hero::Arythea],
        cfg,
        SCENARIO_FIRST_RECONNAISSANCE_2P,
    );
    place_initial_tiles(&mut state);
    state.round_phase = RoundPhase::PlayerTurns;
    state.current_player_index = 0;
    state.players[0].selected_tactic = Some(TacticId::from(TACTIC_EARLY_BIRD));
    state.players[1].selected_tactic = Some(TacticId::from(TACTIC_GREAT_START));
    state.turn_order = vec![state.players[0].id.clone(), state.players[1].id.clone()];
    state
}

fn setup_3p_interactive(seed: u32) -> GameState {
    let mut cfg = first_reconnaissance_3p();
    cfg.interactive_combat_enabled = true;
    let mut state = create_multiplayer_game(
        seed,
        &[Hero::Tovak, Hero::Arythea, Hero::Norowas],
        cfg,
        SCENARIO_FIRST_RECONNAISSANCE_3P,
    );
    place_initial_tiles(&mut state);
    state.round_phase = RoundPhase::PlayerTurns;
    state.current_player_index = 0;
    state.players[0].selected_tactic = Some(TacticId::from(TACTIC_EARLY_BIRD));
    state.players[1].selected_tactic = Some(TacticId::from(TACTIC_GREAT_START));
    state.players[2].selected_tactic = Some(TacticId::from(TACTIC_PLANNING));
    state.turn_order = vec![
        state.players[0].id.clone(),
        state.players[1].id.clone(),
        state.players[2].id.clone(),
    ];
    state
}

fn enter_single_enemy_combat(
    state: &mut GameState,
    player_idx: usize,
    enemy_id: &str,
    copy: u32,
    context: CombatContext,
) {
    let token_id = EnemyTokenId::from(format_enemy_token_id(enemy_id, copy));
    let entry = CombatEnemyEntry::encounter_only(token_id, false);
    execute_enter_combat_entries(
        state,
        player_idx,
        &[entry],
        false,
        None,
        EnterCombatOptions {
            combat_context: context,
            ..Default::default()
        },
    )
    .expect("enter single-enemy combat");
}

#[test]
fn overseer_resolution_scans_cyclic_turn_order_and_skips_non_players() {
    let mut state = setup_3p_interactive(101);
    let p0 = state.players[0].id.clone();
    let p1 = state.players[1].id.clone();
    let p2 = state.players[2].id.clone();

    assert_eq!(resolve_interactive_combat_overseer(&state, &p0), Some(p2.clone()));
    assert_eq!(resolve_interactive_combat_overseer(&state, &p1), Some(p0.clone()));
    assert_eq!(resolve_interactive_combat_overseer(&state, &p2), Some(p1.clone()));

    state.turn_order = vec![
        p0.clone(),
        p1.clone(),
        PlayerId::from(DUMMY_PLAYER_ID),
        PlayerId::from(VOLKARE_ACTOR_ID),
        p2.clone(),
    ];
    assert_eq!(resolve_interactive_combat_overseer(&state, &p0), Some(p2));

    state.scenario_config.interactive_combat_enabled = false;
    assert_eq!(resolve_interactive_combat_overseer(&state, &p0), None);
}

#[test]
fn awaiting_selection_locks_out_fighter_routes_to_overseer_and_redacts_per_viewer() {
    let mut state = setup_3p_interactive(202);
    let p0 = state.players[0].id.clone();
    let p1 = state.players[1].id.clone();
    let p2 = state.players[2].id.clone();

    state.players[0].hand = vec![CardId::from(CARD_RAGE), CardId::from(CARD_SWIFTNESS)];
    let mut undo = UndoStack::new();
    undo.save(&state);
    assert!(undo.can_undo());

    enter_single_enemy_combat(&mut state, 0, ENEMY_PROWLERS, 1, CombatContext::Standard);

    assert_eq!(state.current_player_index, 0);
    assert_eq!(interactive_player_id(&state), Some(&p2));

    assert!(enumerate_legal_actions_with_undo(&state, 0, &undo).actions.is_empty());
    assert!(enumerate_legal_actions_with_undo(&state, 1, &undo).actions.is_empty());

    let overseer_actions = enumerate_legal_actions_with_undo(&state, 2, &undo).actions;
    assert_eq!(overseer_actions.len(), ALL_MANA_COLORS.len());
    for (action, expected_color) in overseer_actions.iter().zip(ALL_MANA_COLORS) {
        assert_eq!(
            *action,
            LegalAction::SelectInteractiveCombatColor {
                color: expected_color
            }
        );
    }

    let res = apply(
        &mut state,
        &mut undo,
        2,
        &LegalAction::SelectInteractiveCombatColor {
            color: ManaColor::Red,
        },
    );
    assert!(!undo.can_undo(), "overseer pick must set undo checkpoint");
    assert_eq!(interactive_player_id(&state), Some(&p0));
    assert!(res.events.iter().any(|e| matches!(
        e,
        GameEvent::InteractiveCombatDieSelected { overseer_id, fighting_player_id }
            if overseer_id == &p2 && fighting_player_id == &p0
    )));
    assert!(res.events.iter().any(|e| matches!(
        e,
        GameEvent::InteractiveCombatDieRevealed {
            fighting_player_id,
            phase: CombatPhase::RangedSiege,
            revealed_color: None,
        } if fighting_player_id == &p0
    )));
    assert!(!res.events.iter().any(|e| matches!(
        e,
        GameEvent::ActionTaken { detail: Some(d), .. } if d.to_lowercase().contains("red")
    )));

    let overseer_view = to_client_state(&state, &p2);
    let fighter_view = to_client_state(&state, &p0);
    let bystander_view = to_client_state(&state, &p1);
    assert_eq!(
        overseer_view.combat.unwrap().interactive_combat.unwrap().selected_color,
        Some(ManaColor::Red)
    );
    let fighter_ic = fighter_view.combat.unwrap().interactive_combat.unwrap();
    assert_eq!(fighter_ic.reveal_status, InteractiveCombatRevealStatus::RuledOutWhite);
    assert_eq!(fighter_ic.selected_color, None);
    let bystander_ic = bystander_view.combat.unwrap().interactive_combat.unwrap();
    assert_eq!(bystander_ic.reveal_status, InteractiveCombatRevealStatus::RuledOutWhite);
    assert_eq!(bystander_ic.selected_color, None);
}

#[test]
fn exclusions_disable_interactive_combat() {
    let mut state = setup_2p_interactive(303);

    let e0 = CombatEnemyEntry::encounter_only(
        EnemyTokenId::from(format_enemy_token_id(ENEMY_PROWLERS, 1)),
        false,
    );
    let e1 = CombatEnemyEntry::encounter_only(
        EnemyTokenId::from(format_enemy_token_id(ENEMY_PROWLERS, 2)),
        false,
    );
    execute_enter_combat_entries(
        &mut state,
        0,
        &[e0, e1],
        false,
        None,
        EnterCombatOptions::default(),
    )
    .expect("two-enemy combat");
    assert!(state.combat.as_ref().unwrap().interactive_combat.is_none());

    enter_single_enemy_combat(
        &mut state,
        0,
        ENEMY_PROWLERS,
        1,
        CombatContext::CooperativeAssault,
    );
    assert!(state.combat.as_ref().unwrap().interactive_combat.is_none());

    enter_single_enemy_combat(&mut state, 0, ENEMY_PROWLERS, 1, CombatContext::GhostlyAttack);
    assert!(state.combat.as_ref().unwrap().interactive_combat.is_none());

    enter_single_enemy_combat(&mut state, 0, ENEMY_PROWLERS, 1, CombatContext::Volkare);
    assert!(state.combat.as_ref().unwrap().interactive_combat.is_none());

    let troop = EnemyTokenId::from(format_enemy_token_id(ENEMY_PROWLERS, 1));
    state.volkare = Some(VolkareState {
        position: Some(HexCoord::new(0, 0)),
        movement_mode: VolkareMovementMode::Static,
        mana_die: ManaColor::Red,
        selected_tactic: None,
        round_order_token_flipped: false,
        is_defeated: false,
        army: Some(VolkareArmyState {
            level: 1,
            tokens: vec![HexEnemy {
                token_id: troop.clone(),
                color: EnemyColor::Green,
                is_revealed: true,
            }],
        }),
        deed_deck: Vec::new(),
        deed_discard: Vec::new(),
        indecisive_unit_marks: Vec::new(),
        extra_hero_skills: Vec::new(),
        slowdown_kills: 0,
        pending_turn: None,
    });
    execute_enter_volkare_combat(
        &mut state,
        0,
        VolkareCombatOptions {
            troop_token_ids: vec![troop],
            pre_rolled_die: Some(ManaColor::White),
            ..Default::default()
        },
    )
    .expect("volkare combat");
    assert!(state.combat.as_ref().unwrap().interactive_combat.is_none());
}

#[test]
fn white_die_reveals_immediately_boosts_ranged_armor_and_fame_and_respects_arcane_immunity() {
    let mut state = setup_2p_interactive(404);
    let p0 = state.players[0].id.clone();
    let base_fame = get_enemy(ENEMY_BLOOD_DEMON).unwrap().fame;
    let base_armor = get_enemy(ENEMY_BLOOD_DEMON).unwrap().armor;

    enter_single_enemy_combat(&mut state, 0, ENEMY_BLOOD_DEMON, 1, CombatContext::Standard);
    let mut undo = UndoStack::new();
    apply(
        &mut state,
        &mut undo,
        1,
        &LegalAction::SelectInteractiveCombatColor {
            color: ManaColor::White,
        },
    );

    let view = to_client_state(&state, &p0);
    let combat = view.combat.unwrap();
    let ic = combat.interactive_combat.unwrap();
    assert_eq!(ic.reveal_status, InteractiveCombatRevealStatus::Revealed);
    assert_eq!(ic.selected_color, Some(ManaColor::White));
    assert_eq!(combat.enemies[0].effective_armor, base_armor + 1);
    assert_eq!(combat.enemies[0].fame, base_fame + 1);

    apply(&mut state, &mut undo, 0, &LegalAction::EndCombatPhase);
    let block_view = to_client_state(&state, &p0);
    assert_eq!(block_view.combat.unwrap().enemies[0].effective_armor, base_armor);
}

#[test]
fn hidden_red_and_blue_defer_fame_until_reveal_and_checkpoint_undo() {
    // 1. Red defeated in RangedSiege while another enemy keeps combat alive -> reveals at Block.
    let mut state = setup_2p_interactive(505);
    let p0 = state.players[0].id.clone();
    let base_fame = get_enemy(ENEMY_PROWLERS).unwrap().fame;
    enter_single_enemy_combat(&mut state, 0, ENEMY_PROWLERS, 1, CombatContext::Standard);
    let mut undo = UndoStack::new();
    apply(
        &mut state,
        &mut undo,
        1,
        &LegalAction::SelectInteractiveCombatColor {
            color: ManaColor::Red,
        },
    );

    let extra_token = EnemyTokenId::from(format_enemy_token_id(ENEMY_PROWLERS, 2));
    state
        .combat
        .as_mut()
        .unwrap()
        .enemies
        .push(mk_engine::combat::build_combat_enemy(
            CombatInstanceId::from("enemy_1"),
            EnemyId::from(ENEMY_PROWLERS),
            1,
            false,
            None,
            CombatEnemyOrigin::EncounterOnly {
                token_id: Some(extra_token),
            },
        ));

    let pre_fame = state.players[0].fame;
    let defeat_events = declare_and_resolve_siege(&mut state, &mut undo, 0, 0, 10);

    assert_eq!(state.players[0].fame, pre_fame + base_fame as i32);
    assert_eq!(state.combat.as_ref().unwrap().fame_gained, base_fame);
    let view = to_client_state(&state, &p0);
    let combat_view = view.combat.unwrap();
    assert_eq!(combat_view.enemies[0].fame, base_fame);
    assert_eq!(combat_view.interactive_combat.unwrap().selected_color, None);
    assert!(defeat_events.iter().any(|e| matches!(
        e,
        GameEvent::EnemyDefeated { fame_gained: Some(f), .. } if *f == base_fame
    )));
    assert!(undo.can_undo(), "attack before reveal is reversible");

    let block_res = apply(&mut state, &mut undo, 0, &LegalAction::EndCombatPhase);
    assert!(!undo.can_undo(), "reveal at Block must checkpoint undo");
    assert_eq!(state.players[0].fame, pre_fame + base_fame as i32 + 1);
    assert_eq!(state.combat.as_ref().unwrap().fame_gained, base_fame + 1);
    assert!(block_res.events.iter().any(|e| matches!(
        e,
        GameEvent::InteractiveCombatDieRevealed {
            phase: CombatPhase::Block,
            revealed_color: Some(ManaColor::Red),
            ..
        }
    )));
    assert!(block_res.events.iter().any(|e| matches!(
        e,
        GameEvent::FameGained { amount: 1, .. }
    )));
    let after_view = to_client_state(&state, &p0);
    assert_eq!(after_view.combat.unwrap().enemies[0].fame, base_fame + 1);

    // 2. Blue defeated in RangedSiege with single enemy (early collapse in end_combat).
    let mut state2 = setup_2p_interactive(606);
    enter_single_enemy_combat(&mut state2, 0, ENEMY_PROWLERS, 1, CombatContext::Standard);
    let mut undo2 = UndoStack::new();
    apply(
        &mut state2,
        &mut undo2,
        1,
        &LegalAction::SelectInteractiveCombatColor {
            color: ManaColor::Blue,
        },
    );
    let pre_fame2 = state2.players[0].fame;
    declare_and_resolve_siege(&mut state2, &mut undo2, 0, 0, 10);
    assert_eq!(state2.players[0].fame, pre_fame2 + base_fame as i32);
    let end_res = apply(&mut state2, &mut undo2, 0, &LegalAction::EndCombatPhase);
    assert!(!undo2.can_undo());
    assert_eq!(state2.players[0].fame, pre_fame2 + base_fame as i32 + 1);
    assert!(end_res.events.iter().any(|e| matches!(
        e,
        GameEvent::FameGained { amount: 1, .. }
    )));
    assert!(end_res.events.iter().any(|e| matches!(
        e,
        GameEvent::InteractiveCombatDieRevealed {
            revealed_color: Some(ManaColor::Blue),
            ..
        }
    )));
}

#[test]
fn single_summoner_bonuses_apply_only_to_target_enemy_not_summoned_enemy() {
    let mut state = setup_2p_interactive(707);
    let p0 = state.players[0].id.clone();
    enter_single_enemy_combat(&mut state, 0, ENEMY_ORC_SUMMONERS, 1, CombatContext::Standard);
    let mut undo = UndoStack::new();
    apply(
        &mut state,
        &mut undo,
        1,
        &LegalAction::SelectInteractiveCombatColor {
            color: ManaColor::Red,
        },
    );

    apply(&mut state, &mut undo, 0, &LegalAction::EndCombatPhase);
    let combat = state.combat.as_ref().unwrap();
    assert_eq!(combat.enemies.len(), 2);
    let target_id = combat
        .interactive_combat
        .as_ref()
        .unwrap()
        .target_enemy_instance_id
        .clone();
    assert_eq!(target_id.as_str(), "enemy_0");
    assert_ne!(combat.enemies[1].instance_id, target_id);
    let summoned = &combat.enemies[1];
    let summoned_id = summoned.instance_id.clone();
    let summoned_def = mk_engine::combat_resolution::enemy_definition(summoned).unwrap();
    let summoned_attack = summoned_def.attack;
    let summoned_fame = summoned_def.fame;
    let view = to_client_state(&state, &p0);
    let visible_summon = &view.combat.unwrap().enemies[0];
    assert_eq!(visible_summon.instance_id, summoned_id);
    assert_eq!(visible_summon.fame, summoned_fame);
    assert_eq!(visible_summon.attack, summoned_attack);
    // Advance Block -> AssignDamage so attacks_damage_remaining exposes actual effective damage.
    apply(&mut state, &mut undo, 0, &LegalAction::EndCombatPhase);
    let assign_view = to_client_state(&state, &p0);
    let assign_summon = &assign_view.combat.unwrap().enemies[0];
    assert_eq!(assign_summon.instance_id, summoned_id);
    assert_eq!(
        assign_summon.attacks_damage_remaining[0].total_damage,
        summoned_attack
    );

    // Blue bonus: +1 Armor in Attack phase and +1 Fame only on enemy_0.
    let mut blue_state = setup_2p_interactive(808);
    let bp0 = blue_state.players[0].id.clone();
    let base_armor = get_enemy(ENEMY_ORC_SUMMONERS).unwrap().armor;
    let base_fame = get_enemy(ENEMY_ORC_SUMMONERS).unwrap().fame;
    enter_single_enemy_combat(
        &mut blue_state,
        0,
        ENEMY_ORC_SUMMONERS,
        1,
        CombatContext::Standard,
    );
    let mut blue_undo = UndoStack::new();
    apply(
        &mut blue_state,
        &mut blue_undo,
        1,
        &LegalAction::SelectInteractiveCombatColor {
            color: ManaColor::Blue,
        },
    );
    apply(&mut blue_state, &mut blue_undo, 0, &LegalAction::EndCombatPhase);
    assert_eq!(
        to_client_state(&blue_state, &bp0)
            .combat
            .unwrap()
            .interactive_combat
            .unwrap()
            .reveal_status,
        InteractiveCombatRevealStatus::RuledOutRed
    );
    apply(&mut blue_state, &mut blue_undo, 0, &LegalAction::EndCombatPhase);
    apply(&mut blue_state, &mut blue_undo, 0, &LegalAction::EndCombatPhase);

    let attack_view = to_client_state(&blue_state, &bp0);
    let attack_combat = attack_view.combat.unwrap();
    assert_eq!(
        attack_combat.interactive_combat.unwrap().reveal_status,
        InteractiveCombatRevealStatus::Revealed
    );
    assert_eq!(attack_combat.enemies.len(), 1);
    assert_eq!(attack_combat.enemies[0].instance_id.as_str(), "enemy_0");
    assert_eq!(attack_combat.enemies[0].effective_armor, base_armor + 1);
    assert_eq!(attack_combat.enemies[0].fame, base_fame + 1);
}

#[test]
fn non_bonus_colors_grant_no_stat_or_fame_bonus_and_reveal_at_attack() {
    for color in [ManaColor::Black, ManaColor::Green, ManaColor::Gold] {
        let mut state = setup_2p_interactive(909);
        let p0 = state.players[0].id.clone();
        let def = get_enemy(ENEMY_PROWLERS).unwrap();
        enter_single_enemy_combat(&mut state, 0, ENEMY_PROWLERS, 1, CombatContext::Standard);
        let mut undo = UndoStack::new();
        apply(
            &mut state,
            &mut undo,
            1,
            &LegalAction::SelectInteractiveCombatColor { color },
        );

        apply(&mut state, &mut undo, 0, &LegalAction::EndCombatPhase);
        let block_ic = to_client_state(&state, &p0)
            .combat
            .unwrap()
            .interactive_combat
            .unwrap();
        assert_eq!(block_ic.reveal_status, InteractiveCombatRevealStatus::RuledOutRed);
        assert_eq!(block_ic.selected_color, None);

        apply(&mut state, &mut undo, 0, &LegalAction::EndCombatPhase);
        apply(&mut state, &mut undo, 0, &LegalAction::EndCombatPhase);

        let attack_view = to_client_state(&state, &p0);
        let enemy = &attack_view.combat.as_ref().unwrap().enemies[0];
        assert_eq!(enemy.effective_armor, def.armor);
        assert_eq!(enemy.fame, def.fame);
        assert_eq!(
            attack_view
                .combat
                .unwrap()
                .interactive_combat
                .unwrap()
                .selected_color,
            Some(color)
        );
    }
}

#[test]
fn other_player_fortified_site_half_fame_includes_settled_interactive_bonus() {
    let mut state = setup_2p_interactive(1010);
    let coord = HexCoord::new(0, 0);
    let p1 = state.players[1].id.clone();
    if let Some(hex) = state.map.hexes.get_mut(&coord.key()) {
        hex.site = Some(Site {
            site_type: SiteType::Keep,
            owner: Some(p1),
            is_conquered: true,
            is_burned: false,
            is_secret: false,
            city_color: None,
            mine_color: None,
            deep_mine_colors: None,
        });
    }
    let token_id = EnemyTokenId::from(format_enemy_token_id(ENEMY_PROWLERS, 1));
    let entry = CombatEnemyEntry::encounter_only(token_id, true);
    execute_enter_combat_entries(
        &mut state,
        0,
        &[entry],
        true,
        Some(coord),
        EnterCombatOptions {
            combat_context: CombatContext::OtherPlayerFortifiedSite,
            ..Default::default()
        },
    )
    .expect("enter rival keep combat");

    let mut undo = UndoStack::new();
    apply(
        &mut state,
        &mut undo,
        1,
        &LegalAction::SelectInteractiveCombatColor {
            color: ManaColor::White,
        },
    );

    let base_fame = get_enemy(ENEMY_PROWLERS).unwrap().fame;
    let pre_fame = state.players[0].fame;
    declare_and_resolve_siege(&mut state, &mut undo, 0, 0, 10);
    assert_eq!(state.players[0].fame, pre_fame + base_fame as i32 + 1);

    apply(&mut state, &mut undo, 0, &LegalAction::EndCombatPhase);
    assert_eq!(state.players[0].fame, pre_fame + (base_fame + 1).div_ceil(2) as i32);
}

#[test]
fn red_die_increases_target_enemy_attack_per_attack_and_block_threshold_and_respects_arcane_immunity() {
    // 1. Single Arcane Immunity enemy (Blood Demon, base attack 6):
    //    Red raises attack to 7 — block with 6 is NOT legal, block with 7 IS legal,
    //    and unblocked AssignDamage reports total_damage == 7.
    let mut state = setup_2p_interactive(1111);
    let p0 = state.players[0].id.clone();
    let base_attack = get_enemy(ENEMY_BLOOD_DEMON).unwrap().attack;
    enter_single_enemy_combat(&mut state, 0, ENEMY_BLOOD_DEMON, 1, CombatContext::Standard);
    let mut undo = UndoStack::new();
    apply(
        &mut state,
        &mut undo,
        1,
        &LegalAction::SelectInteractiveCombatColor {
            color: ManaColor::Red,
        },
    );
    apply(&mut state, &mut undo, 0, &LegalAction::EndCombatPhase); // RangedSiege -> Block

    state.players[0].combat_accumulator.block = base_attack;
    state.players[0].combat_accumulator.block_elements.physical = base_attack;
    let can_block_with_base = enumerate_legal_actions_with_undo(&state, 0, &undo)
        .actions
        .iter()
        .any(|a| matches!(a, LegalAction::DeclareBlock { .. }));
    assert!(
        !can_block_with_base,
        "blocking with base_attack ({base_attack}) must fail against Red +1 Attack"
    );

    state.players[0].combat_accumulator.block = base_attack + 1;
    state.players[0].combat_accumulator.block_elements.physical = base_attack + 1;
    let can_block_with_plus_one = enumerate_legal_actions_with_undo(&state, 0, &undo)
        .actions
        .iter()
        .any(|a| matches!(a, LegalAction::DeclareBlock { .. }));
    assert!(
        can_block_with_plus_one,
        "blocking with base_attack + 1 ({}) must succeed against Red +1 Attack",
        base_attack + 1
    );

    // Leave unblocked and verify AssignDamage exposes total_damage == base_attack + 1.
    state.players[0].combat_accumulator.block = 0;
    state.players[0].combat_accumulator.block_elements.physical = 0;
    apply(&mut state, &mut undo, 0, &LegalAction::EndCombatPhase); // Block -> AssignDamage
    let assign_view = to_client_state(&state, &p0);
    let enemy = &assign_view.combat.unwrap().enemies[0];
    assert_eq!(enemy.attacks_damage_remaining.len(), 1);
    // Blood Demon is Brutal, so Red +1 Attack (6 -> 7) doubles to 14 (not 13).
    assert_eq!(
        enemy.attacks_damage_remaining[0].total_damage,
        (base_attack + 1) * 2
    );

    // 2. Multi-attack enemy (Orc Skirmishers, 2 × 1 Physical): Red grants +1 to EACH attack.
    let mut multi_state = setup_2p_interactive(1212);
    let mp0 = multi_state.players[0].id.clone();
    let multi_attacks = get_enemy(ENEMY_ORC_SKIRMISHERS).unwrap().attacks.unwrap();
    assert_eq!(multi_attacks.len(), 2);
    enter_single_enemy_combat(
        &mut multi_state,
        0,
        ENEMY_ORC_SKIRMISHERS,
        1,
        CombatContext::Standard,
    );
    let mut multi_undo = UndoStack::new();
    apply(
        &mut multi_state,
        &mut multi_undo,
        1,
        &LegalAction::SelectInteractiveCombatColor {
            color: ManaColor::Red,
        },
    );
    apply(&mut multi_state, &mut multi_undo, 0, &LegalAction::EndCombatPhase); // -> Block
    apply(&mut multi_state, &mut multi_undo, 0, &LegalAction::EndCombatPhase); // -> AssignDamage
    let multi_view = to_client_state(&multi_state, &mp0);
    let multi_enemy = &multi_view.combat.unwrap().enemies[0];
    assert_eq!(multi_enemy.attacks_damage_remaining.len(), 2);
    for (idx, printed) in multi_attacks.iter().enumerate() {
        assert_eq!(
            multi_enemy.attacks_damage_remaining[idx].total_damage,
            printed.damage + 1,
            "Red +1 Attack must apply to attack index {idx}"
        );
    }
}

#[test]
fn blue_deferred_on_block_defeat_and_rival_keep_garrison_settlement() {
    // 1. Blue defeated in Block (via DefeatIfBlocked while reveal_status == RuledOutRed)
    //    with a second living enemy keeping combat alive until Attack phase reveal.
    let mut state = setup_2p_interactive(1313);
    let p0 = state.players[0].id.clone();
    let base_fame = get_enemy(ENEMY_PROWLERS).unwrap().fame;
    enter_single_enemy_combat(&mut state, 0, ENEMY_PROWLERS, 1, CombatContext::Standard);
    let mut undo = UndoStack::new();
    apply(
        &mut state,
        &mut undo,
        1,
        &LegalAction::SelectInteractiveCombatColor {
            color: ManaColor::Blue,
        },
    );
    let extra_token = EnemyTokenId::from(format_enemy_token_id(ENEMY_PROWLERS, 2));
    state
        .combat
        .as_mut()
        .unwrap()
        .enemies
        .push(mk_engine::combat::build_combat_enemy(
            CombatInstanceId::from("enemy_1"),
            EnemyId::from(ENEMY_PROWLERS),
            1,
            false,
            None,
            CombatEnemyOrigin::EncounterOnly {
                token_id: Some(extra_token),
            },
        ));
    state.active_modifiers.push(ActiveModifier {
        id: ModifierId::from("test_defeat_if_blocked"),
        source: ModifierSource::Card {
            card_id: CardId::from(CARD_RAGE),
            player_id: p0.clone(),
        },
        duration: ModifierDuration::Combat,
        scope: ModifierScope::OneEnemy {
            enemy_id: "enemy_0".to_string(),
        },
        effect: ModifierEffect::DefeatIfBlocked,
        created_at_round: state.round,
        created_by_player_id: p0.clone(),
    });

    apply(&mut state, &mut undo, 0, &LegalAction::EndCombatPhase); // RangedSiege -> Block (RuledOutRed)
    assert_eq!(
        to_client_state(&state, &p0)
            .combat
            .unwrap()
            .interactive_combat
            .unwrap()
            .reveal_status,
        InteractiveCombatRevealStatus::RuledOutRed
    );

    let pre_fame = state.players[0].fame;
    state.players[0].combat_accumulator.block = 10;
    state.players[0].combat_accumulator.block_elements.physical = 10;
    apply(
        &mut state,
        &mut undo,
        0,
        &LegalAction::DeclareBlock {
            enemy_instance_id: CombatInstanceId::from("enemy_0"),
            attack_index: 0,
        },
    );
    // Block -> AssignDamage triggers DefeatIfBlocked; Blue is still hidden (RuledOutRed).
    apply(&mut state, &mut undo, 0, &LegalAction::EndCombatPhase);
    assert_eq!(state.players[0].fame, pre_fame + base_fame as i32);
    assert_eq!(
        to_client_state(&state, &p0).combat.unwrap().enemies[0].fame,
        base_fame
    );
    assert!(undo.can_undo());

    // AssignDamage -> Attack reveals Blue, awards deferred +1 Fame, emits FameGained, checkpoints undo.
    let attack_res = apply(&mut state, &mut undo, 0, &LegalAction::EndCombatPhase);
    assert!(!undo.can_undo());
    assert_eq!(state.players[0].fame, pre_fame + base_fame as i32 + 1);
    assert!(attack_res.events.iter().any(|e| matches!(
        e,
        GameEvent::InteractiveCombatDieRevealed {
            phase: CombatPhase::Attack,
            revealed_color: Some(ManaColor::Blue),
            ..
        }
    )));
    assert!(attack_res.events.iter().any(|e| matches!(
        e,
        GameEvent::FameGained { amount: 1, .. }
    )));

    // 2. Blue deferred settlement on a rival Keep garrison (`settle_interactive_combat_bonus_fame`
    //    `is_garrison` branch -> half-fame rounded up includes the settled +1).
    let mut keep_state = setup_2p_interactive(1414);
    let coord = HexCoord::new(0, 0);
    let p1 = keep_state.players[1].id.clone();
    if let Some(hex) = keep_state.map.hexes.get_mut(&coord.key()) {
        hex.site = Some(Site {
            site_type: SiteType::Keep,
            owner: Some(p1),
            is_conquered: true,
            is_burned: false,
            is_secret: false,
            city_color: None,
            mine_color: None,
            deep_mine_colors: None,
        });
    }
    let token_id = EnemyTokenId::from(format_enemy_token_id(ENEMY_PROWLERS, 1));
    let entry = CombatEnemyEntry::encounter_only(token_id, true);
    execute_enter_combat_entries(
        &mut keep_state,
        0,
        &[entry],
        true,
        Some(coord),
        EnterCombatOptions {
            combat_context: CombatContext::OtherPlayerFortifiedSite,
            ..Default::default()
        },
    )
    .expect("enter rival keep combat");
    let mut keep_undo = UndoStack::new();
    apply(
        &mut keep_state,
        &mut keep_undo,
        1,
        &LegalAction::SelectInteractiveCombatColor {
            color: ManaColor::Blue,
        },
    );
    let keep_pre_fame = keep_state.players[0].fame;
    declare_and_resolve_siege(&mut keep_state, &mut keep_undo, 0, 0, 10);
    assert_eq!(keep_state.players[0].fame, keep_pre_fame + base_fame as i32);
    apply(&mut keep_state, &mut keep_undo, 0, &LegalAction::EndCombatPhase);
    assert_eq!(
        keep_state.players[0].fame,
        keep_pre_fame + (base_fame + 1).div_ceil(2) as i32
    );
}

fn apply_checked(
    state: &mut GameState,
    undo: &mut UndoStack,
    player_idx: usize,
    action: &LegalAction,
) -> ApplyResult {
    let epoch = state.action_epoch;
    apply_checked_action(state, undo, player_idx, action, epoch)
        .unwrap_or_else(|e| panic!("checked action {action:?} failed: {e:?}"))
}

#[test]
fn hidden_red_vs_blue_matches_in_ranged_siege_dodge_and_weave_branch() {
    let run_branch = |hidden_color: ManaColor| {
        let mut state = setup_2p_interactive(1515);
        state.players[0].hero = Hero::Wolfhawk;
        state.players[0].hand = vec![
            CardId::from(CARD_WOLFHAWK_SWIFT_REFLEXES),
            CardId::from(CARD_DODGE_AND_WEAVE),
        ];
        enter_single_enemy_combat(
            &mut state,
            0,
            ENEMY_ORC_SKIRMISHERS,
            1,
            CombatContext::Standard,
        );
        let mut undo = UndoStack::new();
        apply_checked(
            &mut state,
            &mut undo,
            1,
            &LegalAction::SelectInteractiveCombatColor {
                color: hidden_color,
            },
        );
        apply_checked(
            &mut state,
            &mut undo,
            0,
            &LegalAction::PlayCardBasic {
                hand_index: 0,
                card_id: CardId::from(CARD_WOLFHAWK_SWIFT_REFLEXES),
            },
        );
        apply_checked(&mut state, &mut undo, 0, &LegalAction::ResolveChoice { choice_index: 1 });
        if state.players[0].pending.active.is_some() {
            apply_checked(&mut state, &mut undo, 0, &LegalAction::ResolveChoice { choice_index: 0 });
        }
        apply_checked(
            &mut state,
            &mut undo,
            0,
            &LegalAction::PlayCardBasic {
                hand_index: 0,
                card_id: CardId::from(CARD_DODGE_AND_WEAVE),
            },
        );
        let p0 = state.players[0].id.clone();
        let combat = state.combat.as_ref().unwrap();
        let enemy = &combat.enemies[0];
        let def = enemy_definition(enemy).unwrap();
        let eff_damages: Vec<u32> = (0..2)
            .map(|idx| {
                effective_enemy_attack(combat, enemy, def, idx, &state.active_modifiers, &p0).damage
            })
            .collect();
        let client = to_client_state(&state, &p0);
        let legal = enumerate_legal_actions_with_undo(&state, 0, &undo).actions;
        (eff_damages, client, legal, undo.can_undo())
    };

    let (blue_dmg, blue_client, blue_legal, blue_can_undo) = run_branch(ManaColor::Blue);
    let (red_dmg, red_client, red_legal, red_can_undo) = run_branch(ManaColor::Red);

    assert_eq!(blue_dmg, vec![0, 0]);
    assert_eq!(red_dmg, blue_dmg);
    assert_eq!(
        blue_client
            .combat
            .as_ref()
            .unwrap()
            .interactive_combat
            .as_ref()
            .unwrap()
            .reveal_status,
        InteractiveCombatRevealStatus::RuledOutWhite
    );
    assert_eq!(
        red_client
            .combat
            .as_ref()
            .unwrap()
            .interactive_combat
            .as_ref()
            .unwrap()
            .reveal_status,
        InteractiveCombatRevealStatus::RuledOutWhite
    );
    assert!(blue_can_undo);
    assert_eq!(red_can_undo, blue_can_undo);
    assert_eq!(blue_client.players[0].pending, None);
    assert_eq!(red_client.players[0].pending, blue_client.players[0].pending);
    assert_eq!(red_legal, blue_legal);
}

#[test]
fn hidden_red_vs_blue_matches_for_preplay_legality_and_determinize_state() {
    let setup_golems = |hidden_color: ManaColor| {
        let mut state = setup_2p_interactive(1616);
        state.players[0].hero = Hero::Wolfhawk;
        state.players[0].hand = vec![
            CardId::from(CARD_BLOOD_RITUAL),
            CardId::from(CARD_WOLFHAWK_SWIFT_REFLEXES),
            CardId::from(CARD_DODGE_AND_WEAVE),
        ];
        state.players[0].pure_mana.push(ManaToken {
            color: ManaColor::White,
            source: mk_types::state::ManaTokenSource::Crystal,
            cannot_power_spells: false,
        });
        enter_single_enemy_combat(&mut state, 0, ENEMY_GOLEMS, 1, CombatContext::Standard);
        let mut undo = UndoStack::new();
        apply_checked(
            &mut state,
            &mut undo,
            1,
            &LegalAction::SelectInteractiveCombatColor {
                color: hidden_color,
            },
        );
        // Blood Ritual Basic adds a non-enemy Wound to hand so Dodge and Weave has no attack bonus.
        apply_checked(
            &mut state,
            &mut undo,
            0,
            &LegalAction::PlayCardBasic {
                hand_index: 0,
                card_id: CardId::from(CARD_BLOOD_RITUAL),
            },
        );
        if state.players[0].pending.active.is_some() {
            apply_checked(&mut state, &mut undo, 0, &LegalAction::ResolveChoice { choice_index: 0 });
        }
        // Swift Reflexes Powered (-2 attack) reduces Golems (2 Physical) to 0.
        let sr_idx = state.players[0]
            .hand
            .iter()
            .position(|c| c.as_str() == CARD_WOLFHAWK_SWIFT_REFLEXES)
            .expect("swift reflexes in hand");
        apply_checked(
            &mut state,
            &mut undo,
            0,
            &LegalAction::PlayCardPowered {
                hand_index: sr_idx,
                card_id: CardId::from(CARD_WOLFHAWK_SWIFT_REFLEXES),
                mana_color: Some(BasicManaColor::White),
            },
        );
        if matches!(
            state.players[0].pending.active.as_ref(),
            Some(ActivePending::Choice(c))
                if matches!(c.resolution, ChoiceResolution::ManaSourceSelect { .. })
        ) {
            apply_checked(&mut state, &mut undo, 0, &LegalAction::ResolveChoice { choice_index: 0 });
        }
        let reduce_idx = match state.players[0].pending.active.as_ref() {
            Some(ActivePending::Choice(c)) => c
                .options
                .iter()
                .position(|opt| matches!(opt, CardEffect::SelectCombatEnemy { .. }))
                .expect("Swift Reflexes SelectCombatEnemy option"),
            other => panic!("expected Swift Reflexes choice, got {other:?}"),
        };
        apply_checked(
            &mut state,
            &mut undo,
            0,
            &LegalAction::ResolveChoice {
                choice_index: reduce_idx,
            },
        );
        if state.players[0].pending.active.is_some() {
            apply_checked(&mut state, &mut undo, 0, &LegalAction::ResolveChoice { choice_index: 0 });
        }
        (state, undo)
    };

    let (blue_state, blue_undo) = setup_golems(ManaColor::Blue);
    let (red_state, red_undo) = setup_golems(ManaColor::Red);
    let (green_state, green_undo) = setup_golems(ManaColor::Green);

    let blue_legal = enumerate_legal_actions_with_undo(&blue_state, 0, &blue_undo).actions;
    let red_legal = enumerate_legal_actions_with_undo(&red_state, 0, &red_undo).actions;
    let green_legal = enumerate_legal_actions_with_undo(&green_state, 0, &green_undo).actions;

    let p0 = blue_state.players[0].id.clone();
    let eff_attack = |s: &GameState| {
        let combat = s.combat.as_ref().unwrap();
        let enemy = &combat.enemies[0];
        let def = enemy_definition(enemy).unwrap();
        effective_enemy_attack(combat, enemy, def, 0, &s.active_modifiers, &p0).damage
    };
    let blue_combat = blue_state.combat.as_ref().unwrap();
    for (label, s) in [
        ("Blue", &blue_state),
        ("Red", &red_state),
        ("Green", &green_state),
    ] {
        assert_eq!(
            s.combat
                .as_ref()
                .unwrap()
                .interactive_combat
                .as_ref()
                .unwrap()
                .reveal_status,
            InteractiveCombatRevealStatus::RuledOutWhite,
            "{label} die must remain RuledOutWhite during RangedSiege"
        );
    }
    assert!(blue_state.players[0].pending.active.is_none());
    assert!(
        blue_combat.took_hand_wound_before_attack(&p0),
        "Blood Ritual Basic must record a pre-attack hand wound"
    );
    assert_eq!(
        eff_attack(&blue_state),
        0,
        "Swift Reflexes Powered (-2) must reduce Golems (2) to 0; modifiers={:?}",
        blue_state.active_modifiers
    );
    assert_eq!(eff_attack(&red_state), 0);
    assert_eq!(eff_attack(&green_state), 0);
    assert!(
        !blue_legal.iter().any(|a| matches!(
            a,
            LegalAction::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_DODGE_AND_WEAVE
        )),
        "Dodge and Weave must not be playable when Golems attack is reduced to 0"
    );
    assert_eq!(red_legal, blue_legal);
    assert_eq!(green_legal, blue_legal);

    let orig_legal = enumerate_legal_actions(&green_state, 0).actions;
    let mut saw_red_resample = false;
    for seed in 1..=80u32 {
        let mut rng = RngState::new(seed * 313);
        let det = determinize_state(&green_state, 0, &mut rng);
        if det
            .combat
            .as_ref()
            .and_then(|c| c.interactive_combat.as_ref())
            .and_then(|ic| ic.selected_color)
            == Some(ManaColor::Red)
        {
            saw_red_resample = true;
        }
        assert_eq!(enumerate_legal_actions(&det, 0).actions, orig_legal);
    }
    assert!(saw_red_resample, "expected determinize_state to resample Red");
}

#[test]
fn hidden_red_vs_blue_matches_in_hydra_choice_semantics_and_reveals_with_checkpoint() {
    let run_hydra = |hidden_color: ManaColor| {
        let mut state = setup_2p_interactive(1717);
        state.players[0].hand = vec![CardId::from(CARD_DODGE_AND_WEAVE)];
        enter_single_enemy_combat(&mut state, 0, ENEMY_HYDRA, 1, CombatContext::Standard);
        let mut undo = UndoStack::new();
        apply_checked(
            &mut state,
            &mut undo,
            1,
            &LegalAction::SelectInteractiveCombatColor {
                color: hidden_color,
            },
        );
        apply_checked(
            &mut state,
            &mut undo,
            0,
            &LegalAction::PlayCardBasic {
                hand_index: 0,
                card_id: CardId::from(CARD_DODGE_AND_WEAVE),
            },
        );
        let active = state.players[0].pending.active.as_ref().expect("hydra target choice");
        let sem = (0..3)
            .map(|idx| match describe_pending_choice_option_semantics(active, &state, 0, idx) {
                Some(PendingChoiceOptionSemantics::ChoiceResolution(
                    ChoiceResolutionOptionSemantics::DodgeAndWeaveTarget {
                        target_id,
                        enemy_id,
                        attack_index,
                        damage,
                        element,
                    },
                )) => (target_id, enemy_id, attack_index, damage, element),
                other => panic!("unexpected semantics for Hydra attack {idx}: {other:?}"),
            })
            .collect::<Vec<_>>();
        (state, undo, sem)
    };

    let (blue_state, blue_undo, blue_sem) = run_hydra(ManaColor::Blue);
    let (red_state, red_undo, red_sem) = run_hydra(ManaColor::Red);

    assert!(blue_undo.can_undo());
    assert!(red_undo.can_undo());
    assert_eq!(
        blue_state
            .combat
            .as_ref()
            .unwrap()
            .interactive_combat
            .as_ref()
            .unwrap()
            .reveal_status,
        InteractiveCombatRevealStatus::RuledOutWhite
    );
    assert_eq!(
        red_state
            .combat
            .as_ref()
            .unwrap()
            .interactive_combat
            .as_ref()
            .unwrap()
            .reveal_status,
        InteractiveCombatRevealStatus::RuledOutWhite
    );
    assert_eq!(red_sem, blue_sem);
    for (idx, (_, enemy_id, attack_index, damage, _)) in blue_sem.iter().enumerate() {
        assert_eq!(enemy_id.as_ref().map(|id| id.as_str()), Some(ENEMY_HYDRA));
        assert_eq!(*attack_index, idx);
        assert_eq!(*damage, Some(2));
    }

    // Resolving Dodge and Weave and advancing to Block reveals Red, applies +1 Attack, and checkpoints undo.
    let mut red_state = red_state;
    let mut red_undo = red_undo;
    apply_checked(&mut red_state, &mut red_undo, 0, &LegalAction::ResolveChoice { choice_index: 0 });
    assert!(red_undo.can_undo(), "Dodge and Weave target pick stays reversible before Block");
    apply_checked(&mut red_state, &mut red_undo, 0, &LegalAction::EndCombatPhase);
    assert!(!red_undo.can_undo(), "revealing Red at Block must checkpoint undo");
    let combat = red_state.combat.as_ref().unwrap();
    assert_eq!(
        combat.interactive_combat.as_ref().unwrap().reveal_status,
        InteractiveCombatRevealStatus::Revealed
    );
    let enemy = &combat.enemies[0];
    let def = enemy_definition(enemy).unwrap();
    let p0 = red_state.players[0].id.clone();
    assert_eq!(
        effective_enemy_attack(combat, enemy, def, 0, &red_state.active_modifiers, &p0).damage,
        1,
        "Red +1 Attack (2 + 1 - 2 = 1) applies once revealed at Block"
    );
    assert_eq!(
        effective_enemy_attack(combat, enemy, def, 1, &red_state.active_modifiers, &p0).damage,
        3,
        "Red +1 Attack (2 + 1 = 3) applies to unreduced attacks once revealed at Block"
    );

    // Blue remains hidden until Attack, then reveals with +1 Armor and checkpoints undo.
    let mut blue_state = blue_state;
    let mut blue_undo = blue_undo;
    apply_checked(&mut blue_state, &mut blue_undo, 0, &LegalAction::ResolveChoice { choice_index: 0 });
    apply_checked(&mut blue_state, &mut blue_undo, 0, &LegalAction::EndCombatPhase); // -> Block (RuledOutRed)
    apply_checked(&mut blue_state, &mut blue_undo, 0, &LegalAction::EndCombatPhase); // -> AssignDamage
    assert_eq!(
        to_client_state(&blue_state, &p0)
            .combat
            .unwrap()
            .interactive_combat
            .unwrap()
            .reveal_status,
        InteractiveCombatRevealStatus::RuledOutRed
    );
    // AssignDamage -> Attack reveals Blue, grants +1 Armor, and sets an undo checkpoint.
    blue_undo.save(&blue_state);
    assert!(blue_undo.can_undo());
    apply_checked(&mut blue_state, &mut blue_undo, 0, &LegalAction::EndCombatPhase);
    assert!(!blue_undo.can_undo(), "revealing Blue at Attack must checkpoint undo");
    let blue_view = to_client_state(&blue_state, &p0);
    let blue_combat_view = blue_view.combat.unwrap();
    assert_eq!(
        blue_combat_view.interactive_combat.unwrap().reveal_status,
        InteractiveCombatRevealStatus::Revealed
    );
    let base_armor = get_enemy(ENEMY_HYDRA).unwrap().armor;
    assert_eq!(blue_combat_view.enemies[0].effective_armor, base_armor + 1);
}
