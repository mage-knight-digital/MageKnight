use arrayvec::ArrayVec;
use mk_data::cards::{
    CARD_DETERMINATION, CARD_IMPROVISATION, CARD_MARCH, CARD_RAGE, CARD_STAMINA,
};
use mk_data::enemies::{ENEMY_DIGGERS, ENEMY_HEROES};
use mk_data::enemy_piles::format_enemy_token_id;
use mk_data::levels::{get_level_stats, LEVEL_THRESHOLDS};
use mk_data::scenarios::{
    apply_higher_level_variant, blitz_conquest_2p, full_conquest_2p, solo_conquest,
    SCENARIO_BLITZ_CONQUEST_2P, SCENARIO_FULL_CONQUEST_2P, SCENARIO_SOLO_CONQUEST,
};
use mk_data::skills::SKILL_KRANG_MASTER_OF_CHAOS;
use mk_data::tactics::{TACTIC_EARLY_BIRD, TACTIC_GREAT_START};
use mk_engine::action_pipeline::apply_checked_action;
use mk_engine::combat::{execute_enter_combat_entries, CombatEnemyEntry, EnterCombatOptions};
use mk_engine::fame::award_fame;
use mk_engine::legal_actions::enumerate_legal_actions_with_undo;
use mk_engine::scoring::{calculate_final_scores, calculate_solo_live_score};
use mk_engine::setup::{
    create_multiplayer_game, create_solo_game_with_scenario, place_initial_tiles,
};
use mk_engine::undo::UndoStack;
use mk_types::enums::{
    BasicManaColor, CombatContext, CombatPhase, EnemyColor, Hero, MagicalSealsVariant, ManaColor,
    PvpDefenderAttendance, RoundPhase, SiteType, Terrain, TileId,
};
use mk_types::hex::HexCoord;
use mk_types::ids::{CardId, EnemyTokenId, SkillId, TacticId};
use mk_types::legal_action::LegalAction;
use mk_types::pending::{ActivePending, LevelUpRewardPhase};
use mk_types::state::{GameState, HexEnemy, HexState, ManaToken, ManaTokenSource, Site};

fn apply_ok(
    state: &mut GameState,
    undo: &mut UndoStack,
    player_idx: usize,
    action: &LegalAction,
) {
    let epoch = state.action_epoch;
    if let Err(err) = apply_checked_action(state, undo, player_idx, action, epoch) {
        let legal = enumerate_legal_actions_with_undo(state, player_idx, undo);
        panic!(
            "expected legal action {action:?} for seat {player_idx} to succeed, got {err:?}\npending={:?}\nlegal={:?}",
            state.players[player_idx].pending.active, legal.actions
        );
    }
}

fn select_solo_tactic(state: &mut GameState, undo: &mut UndoStack, tactic_id: &str) {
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

fn select_2p_tactics_p0_first(state: &mut GameState, undo: &mut UndoStack) {
    let first_id = state
        .current_tactic_selector
        .clone()
        .expect("first tactic selector");
    let first_idx = state
        .players
        .iter()
        .position(|p| p.id == first_id)
        .unwrap();
    let second_idx = 1 - first_idx;
    let (t_first, t_second) = if first_idx == 0 {
        (TACTIC_EARLY_BIRD, TACTIC_GREAT_START)
    } else {
        (TACTIC_GREAT_START, TACTIC_EARLY_BIRD)
    };
    apply_ok(
        state,
        undo,
        first_idx,
        &LegalAction::SelectTactic {
            tactic_id: TacticId::from(t_first),
        },
    );
    apply_ok(
        state,
        undo,
        second_idx,
        &LegalAction::SelectTactic {
            tactic_id: TacticId::from(t_second),
        },
    );
    assert_eq!(state.round_phase, RoundPhase::PlayerTurns);
}

/// Resolve all pending even-level LevelUpReward prompts for `player_idx` by picking drawn skill 0
/// and AA offer slot 0; returns the sequence of even levels promoted.
fn resolve_all_level_ups(
    state: &mut GameState,
    undo: &mut UndoStack,
    player_idx: usize,
) -> Vec<u8> {
    let mut promoted_levels = Vec::new();
    while let Some(ActivePending::LevelUpReward(ref reward)) =
        state.players[player_idx].pending.active
    {
        match reward.phase {
            LevelUpRewardPhase::SelectSkill => {
                promoted_levels.push(reward.level);
                apply_ok(
                    state,
                    undo,
                    player_idx,
                    &LegalAction::ChooseLevelUpSkill {
                        skill_index: 0,
                        from_common_pool: false,
                    },
                );
            }
            LevelUpRewardPhase::SelectAdvancedAction => {
                let aa = state.offers.advanced_actions[0].clone();
                apply_ok(
                    state,
                    undo,
                    player_idx,
                    &LegalAction::ChooseLevelUpAdvancedAction {
                        advanced_action_id: aa,
                    },
                );
            }
        }
    }
    promoted_levels
}

fn end_turn_playing_one_card(state: &mut GameState, undo: &mut UndoStack, player_idx: usize) {
    let hand_idx = state.players[player_idx]
        .hand
        .iter()
        .position(|c| c.as_str() == CARD_MARCH)
        .unwrap_or(0);
    let card_id = state.players[player_idx].hand[hand_idx].clone();
    apply_ok(
        state,
        undo,
        player_idx,
        &LegalAction::PlayCardSideways {
            hand_index: hand_idx,
            card_id,
            sideways_as: mk_types::enums::SidewaysAs::Move,
        },
    );
    apply_ok(state, undo, player_idx, &LegalAction::EndTurn);
}

fn make_plain_hex(coord: HexCoord, site: Option<Site>) -> HexState {
    HexState {
        coord,
        terrain: Terrain::Plains,
        tile_id: TileId::StartingA,
        site,
        rampaging_enemies: ArrayVec::new(),
        enemies: ArrayVec::new(),
        ruins_token: None,
        shield_tokens: Vec::new(),
    }
}

// =============================================================================
// Control 1: Single large Fame award vs two smaller awards (same total, no
// per-award bonuses) yield identical levels, skill picks, Command, draw-up,
// and post-turn scoring.
// =============================================================================

#[test]
fn control_single_vs_split_multi_threshold_promotions_match() {
    // Path A: single turn crosses 4 thresholds (Fame 0 -> 21: Levels 2, 3, 4, 5).
    let mut state_a =
        create_solo_game_with_scenario(42, Hero::Arythea, solo_conquest(), SCENARIO_SOLO_CONQUEST);
    place_initial_tiles(&mut state_a);
    let mut undo_a = UndoStack::new();
    select_solo_tactic(&mut state_a, &mut undo_a, TACTIC_EARLY_BIRD);

    award_fame(&mut state_a, 0, LEVEL_THRESHOLDS[4]); // +21 Fame -> Level 5
    // Level-ups must be deferred until EndTurn.
    assert_eq!(state_a.players[0].level, 1);
    assert_eq!(state_a.players[0].command_tokens, 1);
    assert_eq!(state_a.players[0].hand_limit, 5);

    end_turn_playing_one_card(&mut state_a, &mut undo_a, 0);
    let promoted_a = resolve_all_level_ups(&mut state_a, &mut undo_a, 0);

    // Path B: two turns with smaller awards summing to the same +21 Fame (+10 then +11).
    let mut state_b =
        create_solo_game_with_scenario(42, Hero::Arythea, solo_conquest(), SCENARIO_SOLO_CONQUEST);
    place_initial_tiles(&mut state_b);
    let mut undo_b = UndoStack::new();
    select_solo_tactic(&mut state_b, &mut undo_b, TACTIC_EARLY_BIRD);

    award_fame(&mut state_b, 0, 10); // 0 -> 10 (crosses Levels 2 and 3)
    end_turn_playing_one_card(&mut state_b, &mut undo_b, 0);
    let mut promoted_b = resolve_all_level_ups(&mut state_b, &mut undo_b, 0);
    assert_eq!(state_b.players[0].level, 3);
    assert_eq!(state_b.players[0].command_tokens, 2);
    assert_eq!(state_b.players[0].hand_limit, 5);

    award_fame(&mut state_b, 0, 11); // 10 -> 21 (crosses Levels 4 and 5)
    end_turn_playing_one_card(&mut state_b, &mut undo_b, 0);
    promoted_b.extend(resolve_all_level_ups(&mut state_b, &mut undo_b, 0));

    let expected_l5 = get_level_stats(5);
    assert_eq!(promoted_a, vec![2, 4]);
    assert_eq!(promoted_b, vec![2, 4]);

    for (label, s) in [("single-turn", &state_a), ("two-turn", &state_b)] {
        let p = &s.players[0];
        assert_eq!(p.fame, 21, "{label}: fame");
        assert_eq!(p.level, 5, "{label}: level");
        assert_eq!(p.armor, expected_l5.armor, "{label}: armor");
        assert_eq!(p.hand_limit, expected_l5.hand_limit, "{label}: hand_limit");
        assert_eq!(
            p.command_tokens, expected_l5.command_slots,
            "{label}: command_tokens"
        );
        assert_eq!(p.skills.len(), 2, "{label}: exactly 2 skills granted");
        assert_eq!(
            p.hand.len(),
            expected_l5.hand_limit as usize,
            "{label}: drew up to new Level 5 hand limit (6)"
        );
        let live = calculate_solo_live_score(s);
        // Base Fame 21 + Greatest Knowledge (+1 per AA × 2 AAs = +2) = 23.
        assert_eq!(live.base_score, 21, "{label}: base score");
        assert_eq!(live.achievement_points, 2, "{label}: 2 AAs in Greatest Knowledge");
        assert_eq!(live.total_score, 23, "{label}: total post-turn score");
    }
}

// =============================================================================
// Control 2: Blitz cascading line-crossing bonuses match between one large
// award and two smaller awards with the same total.
// =============================================================================

#[test]
fn control_blitz_cascading_single_vs_split_matches() {
    // Blitz starts at Fame 1, +1 Fame per line crossed.
    // Single award +11: 1 -> 12 (crosses L2@3 & L3@8 -> +2 Blitz -> 14 -> crosses L4@14 -> +1 Blitz -> 15).
    // Split awards +2 then +9:
    //   Turn 1: 1 -> 3 (L2 -> +1 -> 4).
    //   Turn 2: 4 -> 13 (L3 -> +1 -> 14 -> L4 -> +1 -> 15).
    let setup_blitz = || {
        let mut s = create_multiplayer_game(
            42,
            &[Hero::Arythea, Hero::Tovak],
            blitz_conquest_2p(),
            SCENARIO_BLITZ_CONQUEST_2P,
        );
        place_initial_tiles(&mut s);
        let mut u = UndoStack::new();
        select_2p_tactics_p0_first(&mut s, &mut u);
        (s, u)
    };

    let (mut state_a, mut undo_a) = setup_blitz();
    award_fame(&mut state_a, 0, 11);
    end_turn_playing_one_card(&mut state_a, &mut undo_a, 0);
    let levels_a = resolve_all_level_ups(&mut state_a, &mut undo_a, 0);

    let (mut state_b, mut undo_b) = setup_blitz();
    award_fame(&mut state_b, 0, 2);
    end_turn_playing_one_card(&mut state_b, &mut undo_b, 0);
    let mut levels_b = resolve_all_level_ups(&mut state_b, &mut undo_b, 0);
    // P1 takes a turn so play returns to P0.
    end_turn_playing_one_card(&mut state_b, &mut undo_b, 1);
    award_fame(&mut state_b, 0, 9);
    end_turn_playing_one_card(&mut state_b, &mut undo_b, 0);
    levels_b.extend(resolve_all_level_ups(&mut state_b, &mut undo_b, 0));

    assert_eq!(levels_a, vec![2, 4]);
    assert_eq!(levels_b, vec![2, 4]);
    assert_eq!(state_a.players[0].fame, 15);
    assert_eq!(state_b.players[0].fame, 15);
    assert_eq!(state_a.players[0].level, 4);
    assert_eq!(state_b.players[0].level, 4);
    assert_eq!(state_a.players[0].skills.len(), 2);
    assert_eq!(state_b.players[0].skills.len(), 2);
}

// =============================================================================
// Bug 1 + Control 3: OtherPlayerFortifiedSite half-Fame reduction under a
// Magical Seal cap loses Fame when defeating Garrison before Rampaging across
// two separate attacks vs one combined attack (same enemies, same total Fame).
// =============================================================================

fn setup_other_player_keep_under_mild_seal() -> (GameState, UndoStack) {
    let mut cfg = full_conquest_2p();
    cfg.variants.magical_seals = Some(MagicalSealsVariant::Mild);
    let mut state = create_multiplayer_game(
        42,
        &[Hero::Arythea, Hero::Tovak],
        cfg,
        SCENARIO_FULL_CONQUEST_2P,
    );
    place_initial_tiles(&mut state);
    let mut undo = UndoStack::new();
    select_2p_tactics_p0_first(&mut state, &mut undo);

    // Mild seals place a seal on Row 3 (threshold 8 -> cap 7).
    assert_eq!(state.magical_seals[0].row, 3);
    assert_eq!(state.magical_seals[0].threshold, 8);

    let keep_coord = HexCoord::new(1, 0);
    let ramp_coord = HexCoord::new(1, -1);
    let p1_id = state.players[1].id.clone();

    let mut keep_hex = make_plain_hex(
        keep_coord,
        Some(Site {
            site_type: SiteType::Keep,
            owner: Some(p1_id.clone()),
            is_conquered: true,
            is_burned: false,
            is_secret: false,
            city_color: None,
            mine_color: None,
            deep_mine_colors: None,
        }),
    );
    let garrison_token = EnemyTokenId::from(format_enemy_token_id(ENEMY_HEROES, 1)); // Gray Keep garrison: armor 4, fame 5 (half ceil = 3)
    keep_hex.enemies.push(HexEnemy {
        token_id: garrison_token.clone(),
        color: EnemyColor::Gray,
        is_revealed: true,
    });
    keep_hex.shield_tokens.push(p1_id);
    state.map.hexes.insert(keep_coord.key(), keep_hex);

    let mut ramp_hex = make_plain_hex(ramp_coord, None);
    let ramp_token = EnemyTokenId::from(format_enemy_token_id(ENEMY_DIGGERS, 1)); // Green rampager: armor 3, fame 2 (full = 2)
    ramp_hex.enemies.push(HexEnemy {
        token_id: ramp_token.clone(),
        color: EnemyColor::Green,
        is_revealed: true,
    });
    state.map.hexes.insert(ramp_coord.key(), ramp_hex);

    // P0 starts at Fame 2 (Room under Row 3 cap of 7 = 5; true total = 2 + 3 + 2 = 7).
    state.players[0].fame = 2;
    state.players[0].position = Some(keep_coord);
    state.players[1].position = Some(HexCoord::new(-1, 0));
    state.players[0].hand = vec![
        CardId::from(CARD_RAGE),
        CardId::from(CARD_RAGE),
        CardId::from(CARD_MARCH),
    ];
    // Clear Source dice so powering Rage spends the Red mana tokens directly without ManaSourceSelect ambiguity.
    state.source.dice.clear();
    // Red mana tokens to power both Rages (4 + 4 = 8 Melee Attack, enough for Heroes 4 + Diggers 3 = 7).
    state.players[0].pure_mana = vec![
        ManaToken {
            color: ManaColor::Red,
            source: ManaTokenSource::Effect,
            cannot_power_spells: false,
        },
        ManaToken {
            color: ManaColor::Red,
            source: ManaTokenSource::Effect,
            cannot_power_spells: false,
        },
    ];

    let entries = [
        CombatEnemyEntry::map_token(keep_coord, garrison_token, true),
        CombatEnemyEntry::map_token(ramp_coord, ramp_token, false),
    ];
    let opts = EnterCombatOptions {
        combat_context: CombatContext::OtherPlayerFortifiedSite,
        assault_origin: Some(HexCoord::new(0, 0)),
        ..Default::default()
    };
    execute_enter_combat_entries(&mut state, 0, &entries, true, Some(keep_coord), opts)
        .expect("enter keep combat");

    // Advance straight to Attack phase (skip Ranged/Siege, Block, AssignDamage with 0 block -> hero wounds ok).
    state.combat.as_mut().unwrap().phase = CombatPhase::Attack;
    (state, undo)
}

#[test]
fn control_other_player_keep_single_attack_under_seal_preserves_full_fame() {
    let (mut state, mut undo) = setup_other_player_keep_under_mild_seal();

    // Declare BOTH enemies as targets first (declare-first combat flow).
    apply_ok(&mut state, &mut undo, 0, &LegalAction::SubsetSelect { index: 0 });
    apply_ok(&mut state, &mut undo, 0, &LegalAction::SubsetSelect { index: 1 });
    if state.players[0].pending.has_active() {
        apply_ok(&mut state, &mut undo, 0, &LegalAction::SubsetConfirm);
    }

    // Power both Rages for 8 Physical Melee Attack (Heroes armor 4 + Diggers armor 3 = 7).
    apply_ok(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardPowered {
            hand_index: 0,
            card_id: CardId::from(CARD_RAGE),
            mana_color: Some(BasicManaColor::Red),
        },
    );
    apply_ok(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardPowered {
            hand_index: 0,
            card_id: CardId::from(CARD_RAGE),
            mana_color: Some(BasicManaColor::Red),
        },
    );
    apply_ok(&mut state, &mut undo, 0, &LegalAction::ResolveAttack);
    apply_ok(&mut state, &mut undo, 0, &LegalAction::EndCombatPhase);

    assert!(state.combat.is_none(), "combat ends once both enemies are defeated");
    // 2 (start) + ceil(5/2)=3 (Keep garrison) + 2 (provoked Diggers) = 7 (within Row 3 cap of 7).
    assert_eq!(state.players[0].fame, 7);
}

#[test]
fn bug_other_player_keep_two_attacks_garrison_first_under_seal_loses_fame() {
    let (mut state, mut undo) = setup_other_player_keep_under_mild_seal();

    // Attack 1: declare Garrison (Heroes, armor 4, fame 5 -> half 3), power Rage #1 (Attack 4), resolve.
    apply_ok(&mut state, &mut undo, 0, &LegalAction::SubsetSelect { index: 0 });
    if state.players[0].pending.has_active() {
        apply_ok(&mut state, &mut undo, 0, &LegalAction::SubsetConfirm);
    }
    apply_ok(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardPowered {
            hand_index: 0,
            card_id: CardId::from(CARD_RAGE),
            mana_color: Some(BasicManaColor::Red),
        },
    );
    apply_ok(&mut state, &mut undo, 0, &LegalAction::ResolveAttack);

    // Attack 2: declare provoked Rampaging enemy (Diggers, armor 3, fame 2), power Rage #2 (Attack 4), resolve.
    apply_ok(&mut state, &mut undo, 0, &LegalAction::SubsetSelect { index: 0 });
    if state.players[0].pending.has_active() {
        apply_ok(&mut state, &mut undo, 0, &LegalAction::SubsetConfirm);
    }
    apply_ok(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardPowered {
            hand_index: 0,
            card_id: CardId::from(CARD_RAGE),
            mana_color: Some(BasicManaColor::Red),
        },
    );
    apply_ok(&mut state, &mut undo, 0, &LegalAction::ResolveAttack);
    apply_ok(&mut state, &mut undo, 0, &LegalAction::EndCombatPhase);

    assert!(state.combat.is_none(), "combat ends once both enemies are defeated");
    // Expected: exact same Fame (7) as the single-attack control above!
    // Actual bug: Attack 1 awards un-halved +5 (clamping Fame 2 -> 7), Attack 2's +2 is discarded
    // by the cap, and end_combat then subtracts 5 - 3 = 2 leaving Fame at 5 instead of 7!
    assert_eq!(
        state.players[0].fame, 7,
        "defeating Garrison then Rampaging in two attacks must yield the same Fame (7) as one combined attack"
    );
}

// =============================================================================
// Bug 2 + Control 4: Blitz line-crossing bonus Fame (`fame_per_level_crossed`)
// dropped when a Partial-Attendance PvP defender crosses Fame thresholds on
// the final turn of a Blitz Conquest game.
// =============================================================================

#[test]
fn control_blitz_own_turn_fame_grants_line_crossing_bonus_before_game_end() {
    let mut state = create_multiplayer_game(
        42,
        &[Hero::Arythea, Hero::Tovak],
        blitz_conquest_2p(),
        SCENARIO_BLITZ_CONQUEST_2P,
    );
    place_initial_tiles(&mut state);
    let mut undo = UndoStack::new();
    select_2p_tactics_p0_first(&mut state, &mut undo);

    // Final round, final turn: P0 already took final turn; P1 takes final turn at Fame 2 (Level 1)
    // and gains +7 Fame (2 -> 9, crossing Level 2@3 and Level 3@8 -> +2 Blitz bonus -> Fame 11).
    state.round = state.scenario_config.total_rounds;
    state.end_of_round_announced_by = Some(state.players[0].id.clone());
    state.players_with_final_turn = vec![state.players[1].id.clone()];
    state.current_player_index = state
        .turn_order
        .iter()
        .position(|id| id == &state.players[1].id)
        .unwrap() as u32;
    state.players[1].fame = 2;
    state.players[1].level = 1;

    award_fame(&mut state, 1, 7);
    end_turn_playing_one_card(&mut state, &mut undo, 1);
    resolve_all_level_ups(&mut state, &mut undo, 1);

    assert!(state.game_ended, "game should end after final turn of final round");
    assert_eq!(state.players[1].fame, 11);
    let scores = calculate_final_scores(&state);
    assert_eq!(scores.player_results[1].base_score, 11);
}

#[test]
fn bug_blitz_partial_pvp_defender_final_turn_loses_line_crossing_bonus_fame() {
    let mut state = create_multiplayer_game(
        42,
        &[Hero::Arythea, Hero::Tovak],
        blitz_conquest_2p(),
        SCENARIO_BLITZ_CONQUEST_2P,
    );
    place_initial_tiles(&mut state);
    let mut undo = UndoStack::new();
    select_2p_tactics_p0_first(&mut state, &mut undo);

    // Final round (Round 4), End of Round NOT announced yet: P0 initiates PvP against P1.
    // P1 spends their last hand card (empty deck!) in Partial Attendance to force P0 to retreat
    // (+7 PvP Fame: 2 -> 9, crossing Level 2@3 and Level 3@8 -> +2 Blitz Fame -> 11).
    // On P1's next turn (empty hand & deck), P1 MUST AnnounceEndOfRound (forfeiting turn),
    // then P0 takes their final turn and the game ends!
    state.round = state.scenario_config.total_rounds;

    // P0 is Level 4 (Fame 14); P1 is Level 1 (Fame 2) with empty deck and 1 Rage in hand.
    state.players[0].fame = 14;
    state.players[0].level = 4;
    state.players[1].fame = 2;
    state.players[1].level = 1;
    state.players[1].deck.clear();

    // Place P0 on Portal (0,0) and P1 on adjacent Plains (1,0), with safe Plains (2,0) for retreat.
    let fight_hex = HexCoord::new(1, 0);
    let retreat_hex = HexCoord::new(2, 0);
    state.map.hexes.insert(fight_hex.key(), make_plain_hex(fight_hex, None));
    state.map.hexes.insert(retreat_hex.key(), make_plain_hex(retreat_hex, None));
    state.players[0].position = Some(fight_hex);
    state.players[1].position = Some(fight_hex);
    state.players[0].hand = vec![
        CardId::from(CARD_MARCH),
        CardId::from(CARD_DETERMINATION),
        CardId::from(CARD_STAMINA),
    ];
    state.players[1].hand = vec![CardId::from(CARD_RAGE)];
    state.players[1].crystals.red = 1;
    state.source.dice.clear();

    // P0 initiates PvP against P1.
    let p1_id = state.players[1].id.clone();
    apply_ok(
        &mut state,
        &mut undo,
        0,
        &LegalAction::InitiatePvp {
            target_player_id: p1_id,
        },
    );
    // P1 chooses Partial Attendance.
    apply_ok(
        &mut state,
        &mut undo,
        1,
        &LegalAction::ChoosePvpAttendance {
            attendance: PvpDefenderAttendance::Partial,
        },
    );
    // Both pass Ranged/Siege -> Melee phase (P0 starts as attacker).
    apply_ok(&mut state, &mut undo, 1, &LegalAction::EndCombatPhase);
    apply_ok(&mut state, &mut undo, 0, &LegalAction::EndCombatPhase);
    // P0 passes Melee attack -> P1 becomes Melee attacker.
    apply_ok(&mut state, &mut undo, 0, &LegalAction::EndCombatPhase);
    // P1 plays their last card (Rage Powered -> Melee Attack 4) -> commits -> P0 passes Block -> P1 forces P0 to retreat (cost 2).
    apply_ok(
        &mut state,
        &mut undo,
        1,
        &LegalAction::PlayCardPowered {
            hand_index: 0,
            card_id: CardId::from(CARD_RAGE),
            mana_color: Some(BasicManaColor::Red),
        },
    );
    apply_ok(&mut state, &mut undo, 1, &LegalAction::ResolveAttack);
    apply_ok(&mut state, &mut undo, 0, &LegalAction::EndCombatPhase);
    apply_ok(
        &mut state,
        &mut undo,
        1,
        &LegalAction::ForcePvpRetreat {
            destination: retreat_hex,
            cost: 2,
        },
    );
    assert!(state.pvp_combat.is_none());

    // P0 ends turn -> P1's turn with empty hand & empty deck -> P1 MUST AnnounceEndOfRound!
    apply_ok(&mut state, &mut undo, 0, &LegalAction::EndTurn);
    apply_ok(&mut state, &mut undo, 1, &LegalAction::AnnounceEndOfRound);
    // P0 takes final turn of final round -> game ends!
    end_turn_playing_one_card(&mut state, &mut undo, 0);
    assert!(state.game_ended, "game should end after final turn of final round");

    // Blitz rulebook: "Whenever you cross a line on the Fame track, you get 1 extra Fame."
    // Crossing Level 2 (3) and Level 3 (8) on Fame 2 -> 9 must award +2 Blitz Fame -> 11.
    let scores = calculate_final_scores(&state);
    assert_eq!(
        scores.player_results[1].base_score, 11,
        "Partial-Attendance PvP defender crossing 2 Fame lines in Blitz must receive +2 Blitz Fame (11, not {})",
        scores.player_results[1].base_score
    );
}

// =============================================================================
// Bug 3 + Control 5: Starting at a Higher Level (`starting_level = 3`,
// `higher_level_draft = true`) combined with Magical Seals strips all
// entitlements under Heavy seals and desyncs draft level vs player level under
// Mild seals.
// =============================================================================

#[test]
fn control_higher_level_start_without_seals_grants_level_3_entitlements() {
    let mut cfg = full_conquest_2p();
    apply_higher_level_variant(&mut cfg, 3, None).unwrap();
    let mut state = create_multiplayer_game(
        42,
        &[Hero::Arythea, Hero::Tovak],
        cfg,
        SCENARIO_FULL_CONQUEST_2P,
    );
    place_initial_tiles(&mut state);
    let mut undo = UndoStack::new();

    assert_eq!(state.players[0].fame, 8);
    assert_eq!(state.players[0].level, 3);
    assert_eq!(state.players[0].command_tokens, 2);
    assert_eq!(
        state.players[0].crystals.red
            + state.players[0].crystals.blue
            + state.players[0].crystals.green
            + state.players[0].crystals.white,
        2
    );
    assert!(matches!(
        state.players[0].pending.active,
        Some(ActivePending::LevelUpReward(ref r)) if r.level == 2
    ));

    apply_ok(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ChooseLevelUpSkill {
            skill_index: 0,
            from_common_pool: false,
        },
    );
    match state.players[0].pending.active.as_ref() {
        Some(ActivePending::HigherLevelDraft(draft)) => {
            assert_eq!(draft.starting_level, 3);
            assert_eq!(draft.free_aas_remaining, 1);
            assert_eq!(draft.influence_remaining, 18);
        }
        other => panic!("expected HigherLevelDraft, got {other:?}"),
    }
}

#[test]
fn bug_higher_level_start_with_heavy_magical_seals_strips_all_entitlements() {
    let mut cfg = full_conquest_2p();
    apply_higher_level_variant(&mut cfg, 3, None).unwrap();
    cfg.variants.magical_seals = Some(MagicalSealsVariant::Heavy);
    let mut state = create_multiplayer_game(
        42,
        &[Hero::Arythea, Hero::Tovak],
        cfg,
        SCENARIO_FULL_CONQUEST_2P,
    );
    place_initial_tiles(&mut state);

    // Configuring Starting at Level 3 with Heavy Magical Seals should not silently drop players
    // to Level 1 with 0 crystals, 0 skill picks, and no HigherLevelDraft!
    assert_eq!(
        state.players[0].level, 3,
        "Higher-Level Start L3 + Heavy seals silently dropped player to Level {} (fame={}, pending={:?})",
        state.players[0].level, state.players[0].fame, state.players[0].pending.active
    );
    assert!(matches!(
        state.players[0].pending.active,
        Some(ActivePending::LevelUpReward(_)) | Some(ActivePending::HigherLevelDraft(_))
    ));
}

#[test]
fn bug_higher_level_start_with_mild_magical_seals_desyncs_draft_level_and_command_tokens() {
    let mut cfg = full_conquest_2p();
    apply_higher_level_variant(&mut cfg, 3, None).unwrap();
    cfg.variants.magical_seals = Some(MagicalSealsVariant::Mild);
    let mut state = create_multiplayer_game(
        42,
        &[Hero::Arythea, Hero::Tovak],
        cfg,
        SCENARIO_FULL_CONQUEST_2P,
    );
    place_initial_tiles(&mut state);
    let mut undo = UndoStack::new();

    // Pick the Level 2 skill to enter HigherLevelDraft.
    apply_ok(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ChooseLevelUpSkill {
            skill_index: 0,
            from_common_pool: false,
        },
    );
    let draft_level = match state.players[0].pending.active.as_ref() {
        Some(ActivePending::HigherLevelDraft(draft)) => draft.starting_level,
        other => panic!("expected HigherLevelDraft, got {other:?}"),
    };
    // Player's actual level (and Command token cap!) must match the HigherLevelDraft level.
    assert_eq!(
        state.players[0].level, draft_level,
        "Higher-Level Start L3 + Mild seals left player at Level {} (command_tokens={}) while granting Level {} draft!",
        state.players[0].level, state.players[0].command_tokens, draft_level
    );
}

// =============================================================================
// Bug 4 + Control 6: Acquiring Krang's `Master of Chaos` via end-of-turn
// Level-Up immediately sets `free_rotate_available = true` on the very next
// turn, even though Krang never had a prior turn where he owned the skill.
// =============================================================================

#[test]
fn control_master_of_chaos_acquired_at_setup_has_no_turn_1_free_rotate() {
    let mut cfg = solo_conquest();
    apply_higher_level_variant(&mut cfg, 2, None).unwrap();
    let mut state = create_solo_game_with_scenario(42, Hero::Krang, cfg, SCENARIO_SOLO_CONQUEST);
    place_initial_tiles(&mut state);
    let mut undo = UndoStack::new();

    // Ensure Master of Chaos is in the drawn pair at index 0.
    if let Some(ActivePending::LevelUpReward(ref mut r)) = state.players[0].pending.active {
        r.drawn_skills[0] = SkillId::from(SKILL_KRANG_MASTER_OF_CHAOS);
    }
    apply_ok(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ChooseLevelUpSkill {
            skill_index: 0,
            from_common_pool: false,
        },
    );
    apply_ok(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ResolveHigherLevelDraft {
            action: mk_types::legal_action::HigherLevelDraftAction::Finish,
        },
    );
    select_solo_tactic(&mut state, &mut undo, TACTIC_EARLY_BIRD);

    let moc = state.players[0]
        .master_of_chaos_state
        .as_ref()
        .expect("Master of Chaos initialized");
    assert!(!moc.free_rotate_available);
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(!legal.actions.contains(&LegalAction::RotateMasterOfChaosFree));
}

#[test]
fn bug_master_of_chaos_acquired_at_level_up_grants_immediate_free_rotate_next_turn() {
    let mut state =
        create_solo_game_with_scenario(42, Hero::Krang, solo_conquest(), SCENARIO_SOLO_CONQUEST);
    place_initial_tiles(&mut state);
    let mut undo = UndoStack::new();
    select_solo_tactic(&mut state, &mut undo, TACTIC_EARLY_BIRD);

    // Keep only Master of Chaos in remaining_hero_skills so Level 2 deterministically draws it.
    state.players[0].remaining_hero_skills = vec![SkillId::from(SKILL_KRANG_MASTER_OF_CHAOS)];
    state.players[0].hand = vec![
        CardId::from(CARD_MARCH),
        CardId::from(CARD_STAMINA),
        CardId::from(CARD_IMPROVISATION),
    ];

    // Cross Level 2 on Turn 1, end turn, pick Master of Chaos + AA.
    award_fame(&mut state, 0, LEVEL_THRESHOLDS[1]); // 3 Fame -> Level 2
    end_turn_playing_one_card(&mut state, &mut undo, 0);
    let promoted = resolve_all_level_ups(&mut state, &mut undo, 0);
    assert_eq!(promoted, vec![2]);

    // Now at the start of Turn 2: Krang ONLY just acquired Master of Chaos at the end of Turn 1.
    // He never had a previous turn on which he owned the skill and did not use it!
    let moc = state.players[0]
        .master_of_chaos_state
        .as_ref()
        .expect("Master of Chaos initialized");
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(
        !moc.free_rotate_available && !legal.actions.contains(&LegalAction::RotateMasterOfChaosFree),
        "Master of Chaos acquired during LevelUpRewards must not grant RotateMasterOfChaosFree on the immediately following turn"
    );
}
