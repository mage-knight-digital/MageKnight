//! Rotation 2 adversarial engine correctness discovery — topic: `progression`.
//!
//! Covers:
//! 1. Sparing Power stashed cards deleted across round reset (`end_turn.rs:reset_player_round`)
//!    + passing `from_setup` control flipping Sparing Power before round end.
//! 2. Mountain Lore hand-limit bonus lost on the final turn of a round
//!    (`end_turn.rs:finish_end_turn_after_level_ups` / `finish_player_round_draw_and_maintenance`)
//!    + passing controls for non-final turn Mountain Lore and final-turn Temporal Portal.
//! 3. Conquer and Hold 4P Team Mode: allied Mage Tower fails to trigger turn-start mana
//!    (`end_turn.rs:apply_turn_start_site_mana`)
//!    + passing controls for own Mage Tower and allied Keep hand-limit parity.
//! 4. CrystalRoll Gold die at maxed crystals (3/3/3/3) grants spurious +1 Fame
//!    (`action_pipeline/sites.rs:resolve_crystal_rolls`)
//!    + passing controls for open crystal slot, basic Red roll at max, and Black roll at max.
//! 5. Clean progression controls: Keep+City max bonus, Planning tactic + Glade wound removal,
//!    mid-reward CrystalRoll black-die level-up unlocking Command slot before Unit reward,
//!    Volkare 1P two-even-level-up common pool auto-lowest AA, and Action Upgrades dual-color
//!    matching & deck conservation.

use arrayvec::ArrayVec;
use mk_data::cards::{
    CARD_MARCH, CARD_MOUNTAIN_LORE, CARD_POWER_OF_CRYSTALS, CARD_STAMINA, CARD_TEMPORAL_PORTAL,
    CARD_WOUND,
};
use mk_data::scenarios::{
    get_scenario, SCENARIO_CONQUER_AND_HOLD_4P_REVEALED, SCENARIO_FULL_CONQUEST_2P,
    SCENARIO_SOLO_CONQUEST, SCENARIO_VOLKARES_RETURN_1P,
};
use mk_data::tactics::{
    TACTIC_EARLY_BIRD, TACTIC_FROM_THE_DUSK, TACTIC_PLANNING, TACTIC_SPARING_POWER,
};
use mk_data::units::{UNIT_HERBALIST, UNIT_PEASANTS};
use mk_engine::action_pipeline::apply_checked_action;
use mk_engine::legal_actions::enumerate_legal_actions_with_undo;
use mk_engine::scoring::owned_player_cards;
use mk_engine::setup::{
    create_multiplayer_game, create_solo_game_with_scenario, place_initial_tiles,
    try_create_multiplayer_game_with_teams,
};
use mk_engine::undo::UndoStack;
use mk_types::enums::{
    BasicManaColor, Hero, ManaColor, RoundPhase, SidewaysAs, SiteType, Team, Terrain, TileId,
    TimeOfDay, UnitState,
};
use mk_types::scoring::ExpansionId;
use mk_types::hex::HexCoord;
use mk_types::ids::{CardId, TacticId, UnitId, UnitInstanceId};
use mk_types::legal_action::{
    ActionUpgradesAction, HigherLevelDraftAction, LegalAction as A, TacticDecisionData,
};
use mk_types::pending::{DeferredPending, SiteReward};
use mk_types::rng::RngState;
use mk_types::state::{GameState, HexState, PlayerUnit, Site};

fn step(state: &mut GameState, undo: &mut UndoStack, player_idx: usize, action: &A) {
    let epoch = state.action_epoch;
    apply_checked_action(state, undo, player_idx, action, epoch).unwrap_or_else(|e| {
        panic!(
            "apply_checked_action failed for player {player_idx} action {action:?}: {e:?}"
        )
    });
}

fn step_matching<F>(state: &mut GameState, undo: &mut UndoStack, player_idx: usize, pred: F) -> A
where
    F: Fn(&A) -> bool,
{
    let legal = enumerate_legal_actions_with_undo(state, player_idx, undo);
    let action = legal
        .actions
        .iter()
        .find(|a| pred(a))
        .cloned()
        .unwrap_or_else(|| {
            panic!(
                "No matching legal action for player {player_idx}; legal={:?}",
                legal.actions
            )
        });
    step(state, undo, player_idx, &action);
    action
}

fn find_rng_seed_for_roll(target_roll: u32) -> RngState {
    for seed in 1u32..5000 {
        let mut rng = RngState::new(seed);
        if rng.next_int(0, 5) == target_roll {
            return RngState::new(seed);
        }
    }
    panic!("No RNG seed found for roll {target_roll}");
}

/// Advance Round 1 (Day) of Solo Conquest via pure legal actions until Round 2 (Night) TacticsSelection.
fn play_solo_conquest_to_night_2(seed: u32) -> (GameState, UndoStack) {
    let config = get_scenario(SCENARIO_SOLO_CONQUEST).unwrap();
    let mut state =
        create_solo_game_with_scenario(seed, Hero::Arythea, config, SCENARIO_SOLO_CONQUEST);
    place_initial_tiles(&mut state);
    let mut undo = UndoStack::new();

    step(
        &mut state,
        &mut undo,
        0,
        &A::SelectTactic {
            tactic_id: TacticId::from(TACTIC_EARLY_BIRD),
        },
    );

    for _ in 0..40 {
        if state.round == 2 && state.round_phase == RoundPhase::TacticsSelection {
            return (state, undo);
        }
        let legal = enumerate_legal_actions_with_undo(&state, 0, &undo).actions;
        if let Some(a) = legal.iter().find(|a| {
            matches!(
                a,
                A::PlayCardSideways {
                    sideways_as: SidewaysAs::Move,
                    ..
                }
            )
        }) {
            step(&mut state, &mut undo, 0, a);
        }
        let legal2 = enumerate_legal_actions_with_undo(&state, 0, &undo).actions;
        if let Some(a) = legal2
            .iter()
            .find(|a| matches!(a, A::EndTurn | A::ForfeitTurn))
        {
            step(&mut state, &mut undo, 0, a);
        } else {
            panic!("Stuck advancing Round 1; legal={legal2:?}");
        }
    }
    panic!("Did not reach Round 2 TacticsSelection");
}

/// Run Round 2 (Night) with Sparing Power from pure `from_setup`.
/// When `flip_on_final_turn == false`, stashes on every turn including the final turn.
/// When `flip_on_final_turn == true`, flips (`SparingPowerTake`) on the final turn once EoR is announced.
fn run_sparing_power_night_2(seed: u32, flip_on_final_turn: bool) -> (GameState, usize) {
    let (mut state, mut undo) = play_solo_conquest_to_night_2(seed);
    assert_eq!(state.time_of_day, TimeOfDay::Night);
    assert_eq!(owned_player_cards(&state.players[0]).count(), 16);

    step(
        &mut state,
        &mut undo,
        0,
        &A::SelectTactic {
            tactic_id: TacticId::from(TACTIC_SPARING_POWER),
        },
    );

    let mut stashed_before_round_end = 0usize;
    for _ in 0..40 {
        if state.round == 3 {
            return (state, stashed_before_round_end);
        }
        let legal = enumerate_legal_actions_with_undo(&state, 0, &undo).actions;
        let has_stash = legal.iter().any(|a| {
            matches!(
                a,
                A::ResolveTacticDecision {
                    data: TacticDecisionData::SparingPowerStash
                }
            )
        });
        let has_take = legal.iter().any(|a| {
            matches!(
                a,
                A::ResolveTacticDecision {
                    data: TacticDecisionData::SparingPowerTake
                }
            )
        });
        if has_stash || has_take {
            let eor_announced = state.end_of_round_announced_by.is_some();
            if flip_on_final_turn && eor_announced && has_take {
                step(
                    &mut state,
                    &mut undo,
                    0,
                    &A::ResolveTacticDecision {
                        data: TacticDecisionData::SparingPowerTake,
                    },
                );
            } else if has_stash {
                step(
                    &mut state,
                    &mut undo,
                    0,
                    &A::ResolveTacticDecision {
                        data: TacticDecisionData::SparingPowerStash,
                    },
                );
            } else {
                step(
                    &mut state,
                    &mut undo,
                    0,
                    &A::ResolveTacticDecision {
                        data: TacticDecisionData::SparingPowerTake,
                    },
                );
            }
            continue;
        }
        if let Some(a) = legal.iter().find(|a| {
            matches!(
                a,
                A::PlayCardSideways {
                    sideways_as: SidewaysAs::Move,
                    ..
                }
            )
        }) {
            step(&mut state, &mut undo, 0, a);
        }
        stashed_before_round_end = state.players[0].tactic_state.sparing_power_stored.len();
        let legal2 = enumerate_legal_actions_with_undo(&state, 0, &undo).actions;
        if let Some(a) = legal2
            .iter()
            .find(|a| matches!(a, A::EndTurn | A::ForfeitTurn))
        {
            step(&mut state, &mut undo, 0, a);
        } else {
            panic!("Stuck in Round 2; legal={legal2:?}");
        }
    }
    panic!("Did not reach Round 3");
}

// =============================================================================
// DEFECT 1: Sparing Power stashed cards deleted at round end (pure from_setup)
// =============================================================================

#[test]
fn sparing_power_stashed_cards_preserved_across_round_end() {
    // Pure from_setup in Solo Conquest (seed 42): stash under Sparing Power every turn
    // of Round 2 (Night) while Dummy exhausts its deck and announces End of Round.
    // Rulebook p.4 ("Prepare the Round", line 151): "Shuffles all their Deed cards to
    // create a new Deed deck."
    let (state, stashed_before_round_end) = run_sparing_power_night_2(42, false);
    assert!(
        stashed_before_round_end >= 1,
        "Precondition failed: expected >= 1 stashed card entering round end, got {stashed_before_round_end}"
    );
    let owned_after = owned_player_cards(&state.players[0]).count();
    assert_eq!(
        owned_after, 16,
        "Cards stored under Sparing Power ({stashed_before_round_end} stashed) must shuffle back into Deed deck at round end, not be deleted (observed {owned_after} owned cards)"
    );
}

#[test]
fn control_sparing_power_flipped_before_round_end_preserves_all_cards() {
    // Matched pure from_setup control (same seed 42, same Round 1 & Round 2):
    // changing ONE variable — flipping Sparing Power on the final turn via SparingPowerTake.
    let (state, stashed_before_round_end) = run_sparing_power_night_2(42, true);
    assert_eq!(stashed_before_round_end, 0);
    let owned_after = owned_player_cards(&state.players[0]).count();
    assert_eq!(owned_after, 16);
}

// =============================================================================
// DEFECT 2: Mountain Lore hand-limit bonus lost on final turn of a Round
// =============================================================================

/// Find a pure `from_setup` Solo Conquest Higher-Level Start (Level 3, Lost Legion) state
/// where the player legally drafts `target_card` via `ClaimFreeAdvancedAction`, starts Round 1
/// with `target_card` in hand, moves on Turn 1 onto a safe Plains hex `staging_coord` adjacent
/// to `(0, 0)` that borders an unprovoked empty Hills hex `hills_coord`, and begins Turn 2
/// with `target_card` still in hand and End of Round not yet announced.
fn setup_higher_level_staged_next_to_hills(
    target_card: &str,
) -> (GameState, UndoStack, HexCoord, u32) {
    for seed in 1u32..4000 {
        let mut config = get_scenario(SCENARIO_SOLO_CONQUEST).unwrap();
        config.starting_level = 3;
        config.higher_level_draft = true;
        if !config.enabled_expansions.contains(&ExpansionId::LostLegion) {
            config.enabled_expansions.push(ExpansionId::LostLegion);
        }
        let mut state = create_solo_game_with_scenario(
            seed,
            Hero::Arythea,
            config,
            SCENARIO_SOLO_CONQUEST,
        );
        place_initial_tiles(&mut state);

        let portal = state.players[0].position.unwrap();
        let staged_pair = portal.neighbors().into_iter().find_map(|staging| {
            let sh = state.map.hexes.get(&staging.key())?;
            if sh.terrain != Terrain::Plains || !sh.enemies.is_empty() || sh.site.is_some() {
                return None;
            }
            let hills = staging.neighbors().into_iter().find(|&h_coord| {
                if h_coord == portal {
                    return false;
                }
                let Some(hh) = state.map.hexes.get(&h_coord.key()) else {
                    return false;
                };
                if hh.terrain != Terrain::Hills || !hh.enemies.is_empty() || hh.site.is_some() {
                    return false;
                }
                // Avoid rampaging provocation when moving staging -> hills.
                let provokes = staging.neighbors().into_iter().any(|adj| {
                    h_coord.neighbors().contains(&adj)
                        && state
                            .map
                            .hexes
                            .get(&adj.key())
                            .is_some_and(|ah| !ah.rampaging_enemies.is_empty() && !ah.enemies.is_empty())
                });
                !provokes
            })?;
            Some((staging, hills))
        });
        let Some((staging_coord, hills_coord)) = staged_pair else {
            continue;
        };

        let mut undo = UndoStack::new();
        // Resolve Level 2 initial skill pick (index 0 from drawn pair).
        step_matching(&mut state, &mut undo, 0, |a| {
            matches!(
                a,
                A::ChooseLevelUpSkill {
                    skill_index: 0,
                    from_common_pool: false
                }
            )
        });

        let aa_idx = match state.players[0].pending.active {
            Some(mk_types::pending::ActivePending::HigherLevelDraft(ref d)) => {
                d.drawn_aas.iter().position(|c| c.as_str() == target_card)
            }
            _ => None,
        };
        let Some(index) = aa_idx else {
            continue;
        };

        step(
            &mut state,
            &mut undo,
            0,
            &A::ResolveHigherLevelDraft {
                action: HigherLevelDraftAction::ClaimFreeAdvancedAction { index },
            },
        );
        step(
            &mut state,
            &mut undo,
            0,
            &A::ResolveHigherLevelDraft {
                action: HigherLevelDraftAction::Finish,
            },
        );
        if !state.players[0]
            .hand
            .iter()
            .any(|c| c.as_str() == target_card)
        {
            continue;
        }
        // Pick Early Bird so player acts first in Round 1.
        step(
            &mut state,
            &mut undo,
            0,
            &A::SelectTactic {
                tactic_id: TacticId::from(TACTIC_EARLY_BIRD),
            },
        );
        // Turn 1: play 2 other cards sideways for Move 2, step onto staging_coord (Plains, cost 2), EndTurn.
        for _ in 0..2 {
            step_matching(&mut state, &mut undo, 0, |a| {
                matches!(
                    a,
                    A::PlayCardSideways {
                        card_id,
                        sideways_as: SidewaysAs::Move,
                        ..
                    } if card_id.as_str() != target_card
                )
            });
        }
        let can_stage = enumerate_legal_actions_with_undo(&state, 0, &undo)
            .actions
            .iter()
            .any(|a| matches!(a, A::Move { target, .. } if *target == staging_coord));
        if !can_stage {
            continue;
        }
        step_matching(&mut state, &mut undo, 0, |a| {
            matches!(a, A::Move { target, .. } if *target == staging_coord)
        });
        step(&mut state, &mut undo, 0, &A::EndTurn);
        if state.round == 1 && state.end_of_round_announced_by.is_none() {
            println!("staged {target_card} seed={seed} staging={staging_coord:?} hills={hills_coord:?}");
            return (state, undo, hills_coord, seed);
        }
    }
    panic!("Could not find from_setup seed for {target_card} staged adjacent to Hills");
}

#[test]
fn mountain_lore_hills_bonus_carries_over_on_final_turn_of_round() {
    // Pure from_setup (Solo Conquest, Lost Legion, Higher-Level Start L3):
    // Hold Mountain Lore on staging Plains until Dummy announces End of Round, then on the
    // final turn of Round 1 play Mountain Lore Basic (Move 3), move onto adjacent Hills
    // (cost 3), and EndTurn.
    // Rulebook lines 152 & 171 + Mountain Lore card text: "If you end your turn in hills,
    // your Hand limit is higher by 1 the next time you draw cards" transfers to Round 2 draw.
    let (mut state, mut undo, hills_coord, seed) =
        setup_higher_level_staged_next_to_hills(CARD_MOUNTAIN_LORE);
    assert_eq!(state.players[0].hand_limit, 5, "seed {seed}");

    // Play 1 other non-Mountain-Lore card sideways each turn until Dummy announces EoR.
    for _ in 0..20 {
        if state.end_of_round_announced_by.is_some() {
            break;
        }
        step_matching(&mut state, &mut undo, 0, |a| {
            matches!(
                a,
                A::PlayCardSideways {
                    card_id,
                    sideways_as: SidewaysAs::Move,
                    ..
                } if card_id.as_str() != CARD_MOUNTAIN_LORE
            )
        });
        step(&mut state, &mut undo, 0, &A::EndTurn);
    }
    assert!(
        state.end_of_round_announced_by.is_some(),
        "Precondition failed (seed {seed}): expected Dummy to announce End of Round"
    );
    assert_eq!(state.round, 1);

    // Final turn of Round 1: play Mountain Lore Basic -> Move 3 -> move onto Hills -> EndTurn.
    step_matching(&mut state, &mut undo, 0, |a| {
        matches!(a, A::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_MOUNTAIN_LORE)
    });
    step_matching(&mut state, &mut undo, 0, |a| {
        matches!(a, A::Move { target, .. } if *target == hills_coord)
    });
    step(&mut state, &mut undo, 0, &A::EndTurn);

    assert_eq!(state.round, 2, "seed {seed}: should have transitioned to Round 2");
    assert_eq!(
        state.players[0].hand.len(),
        6,
        "seed {seed}: Mountain Lore Basic on Hills during final turn of Round 1 must grant +1 hand limit (6 cards) on Round 2 opening draw"
    );
}

#[test]
fn control_mountain_lore_hills_bonus_applies_on_non_final_turn() {
    // Matched pure from_setup control (identical seed, setup, card, and Hills move):
    // changing ONE variable — playing Mountain Lore on Turn 2 (non-final turn).
    let (mut state, mut undo, hills_coord, seed) =
        setup_higher_level_staged_next_to_hills(CARD_MOUNTAIN_LORE);
    assert!(state.end_of_round_announced_by.is_none());

    step_matching(&mut state, &mut undo, 0, |a| {
        matches!(a, A::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_MOUNTAIN_LORE)
    });
    step_matching(&mut state, &mut undo, 0, |a| {
        matches!(a, A::Move { target, .. } if *target == hills_coord)
    });
    step(&mut state, &mut undo, 0, &A::EndTurn);

    assert_eq!(state.round, 1);
    assert_eq!(
        state.players[0].hand.len(),
        6,
        "seed {seed}: Mountain Lore Basic on Hills during a normal turn draws 6 (5 + 1)"
    );
}

#[test]
fn control_temporal_portal_bonus_carries_over_on_final_turn_of_round() {
    // Matched pure from_setup control comparing card phrasing:
    // Temporal Portal Basic ("your Hand limit is higher by 1 the next time you draw cards")
    // played on the final turn of Round 1 DOES carry over to Round 2 draw (6 cards).
    let (mut state, mut undo, _hills_coord, seed) =
        setup_higher_level_staged_next_to_hills(CARD_TEMPORAL_PORTAL);
    assert_eq!(state.players[0].hand_limit, 5, "seed {seed}");

    for _ in 0..20 {
        if state.end_of_round_announced_by.is_some() {
            break;
        }
        step_matching(&mut state, &mut undo, 0, |a| {
            matches!(
                a,
                A::PlayCardSideways {
                    card_id,
                    sideways_as: SidewaysAs::Move,
                    ..
                } if card_id.as_str() != CARD_TEMPORAL_PORTAL
            )
        });
        step(&mut state, &mut undo, 0, &A::EndTurn);
    }
    assert!(state.end_of_round_announced_by.is_some());

    step_matching(&mut state, &mut undo, 0, |a| {
        matches!(a, A::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_TEMPORAL_PORTAL)
    });
    // Resolve Temporal Portal optional movement choice (stay on current space or move).
    if state.players[0].pending.has_active() {
        step_matching(&mut state, &mut undo, 0, |a| {
            matches!(a, A::ResolveChoice { choice_index: 0 })
        });
    }
    step(&mut state, &mut undo, 0, &A::EndTurn);

    assert_eq!(state.round, 2);
    assert_eq!(
        state.players[0].hand.len(),
        6,
        "seed {seed}: Temporal Portal Basic on final turn of Round 1 carries +1 to Round 2 draw"
    );
}

// =============================================================================
// DEFECT 3: Conquer and Hold 4P Teams — Allied Mage Tower Turn-Start Mana
// =============================================================================

/// Build a 4P Team Conquer and Hold (Revealed) game in Round 1 PlayerTurns right before
/// Player 0's turn starts (current actor is Player 3 ready to EndTurn into Player 0).
/// Note: `injected` site ownership & positions on the real revealed map.
fn setup_conquer_and_hold_4p_teams_sites() -> (GameState, Vec<HexCoord>, Vec<HexCoord>) {
    let mut config = get_scenario(SCENARIO_CONQUER_AND_HOLD_4P_REVEALED).unwrap();
    config.teams_enabled = true;
    let mut state = try_create_multiplayer_game_with_teams(
        42,
        &[Hero::Arythea, Hero::Tovak, Hero::Goldyx, Hero::Norowas],
        Some(&[Team::TeamA, Team::TeamA, Team::TeamB, Team::TeamB]),
        config,
        SCENARIO_CONQUER_AND_HOLD_4P_REVEALED,
    )
    .unwrap();
    place_initial_tiles(&mut state);
    state.round_phase = RoundPhase::PlayerTurns;
    state.time_of_day = TimeOfDay::Day;

    let towers: Vec<HexCoord> = state
        .map
        .hexes
        .values()
        .filter(|h| {
            h.site
                .as_ref()
                .is_some_and(|s| s.site_type == SiteType::MageTower)
        })
        .map(|h| h.coord)
        .collect();
    let keeps: Vec<HexCoord> = state
        .map
        .hexes
        .values()
        .filter(|h| h.site.as_ref().is_some_and(|s| s.site_type == SiteType::Keep))
        .map(|h| h.coord)
        .collect();
    assert!(towers.len() >= 2 && keeps.len() >= 2);
    // Ensure we pick two towers and two keeps with distance > 1.
    let mut far_towers = Vec::new();
    for &a in &towers {
        for &b in &towers {
            if a.distance(b) > 1 {
                far_towers = vec![a, b];
                break;
            }
        }
        if !far_towers.is_empty() {
            break;
        }
    }
    let mut far_keeps = Vec::new();
    for &a in &keeps {
        for &b in &keeps {
            if a.distance(b) > 1 {
                far_keeps = vec![a, b];
                break;
            }
        }
        if !far_keeps.is_empty() {
            break;
        }
    }
    assert_eq!(far_towers.len(), 2);
    assert_eq!(far_keeps.len(), 2);
    (state, far_towers, far_keeps)
}

#[test]
fn conquer_and_hold_team_ally_mage_tower_grants_turn_start_mana() {
    // Injected conquered tower ownership on real Conquer & Hold 4P Teams map,
    // driven through checked actions (P3 plays sideways + EndTurn -> P0 turn start).
    // Rulebook line 1873-1874 (Conquer and Hold -> Team Rules):
    // "When in, or close to an allied keep, their Hand limit is also increased, but only for
    // the keeps they own themselves, if any. The same applies to mage towers and extra mana."
    let (mut state, towers, _) = setup_conquer_and_hold_4p_teams_sites();
    let p0_id = state.players[0].id.clone();
    let p1_id = state.players[1].id.clone(); // TeamA ally of P0

    // P0 owns towers[0] (distant); ally P1 owns towers[1].
    for (coord, owner) in [(towers[0], p0_id.clone()), (towers[1], p1_id.clone())] {
        let hex = state.map.hexes.get_mut(&coord.key()).unwrap();
        hex.enemies.clear();
        hex.shield_tokens = vec![owner.clone()];
        let site = hex.site.as_mut().unwrap();
        site.is_conquered = true;
        site.owner = Some(owner);
    }

    // Place P0 on ally P1's Mage Tower (towers[1]), distant from P0's own towers[0].
    state.players[0].position = Some(towers[1]);
    state.players[0].pure_mana.clear();
    // P3 ends turn so P0's turn starts cleanly via apply_checked_action.
    state.current_player_index = 3;
    state.turn_order = state.players.iter().map(|p| p.id.clone()).collect();
    let mut undo = UndoStack::new();
    step_matching(&mut state, &mut undo, 3, |a| {
        matches!(
            a,
            A::PlayCardSideways {
                sideways_as: SidewaysAs::Move,
                ..
            }
        )
    });
    step(&mut state, &mut undo, 3, &A::EndTurn);

    let gold_tokens = state.players[0]
        .pure_mana
        .iter()
        .filter(|t| t.color == ManaColor::Gold)
        .count();
    assert_eq!(
        gold_tokens, 1,
        "P0 owns 1 Mage Tower and started turn on ally P1's conquered Mage Tower: must gain 1 Gold mana token"
    );
}

#[test]
fn control_conquer_and_hold_team_own_mage_tower_grants_turn_start_mana() {
    // Matched control changing ONE variable: P0 stands on their OWN Mage Tower (towers[0]).
    let (mut state, towers, _) = setup_conquer_and_hold_4p_teams_sites();
    let p0_id = state.players[0].id.clone();
    let p1_id = state.players[1].id.clone();

    for (coord, owner) in [(towers[0], p0_id.clone()), (towers[1], p1_id.clone())] {
        let hex = state.map.hexes.get_mut(&coord.key()).unwrap();
        hex.enemies.clear();
        hex.shield_tokens = vec![owner.clone()];
        let site = hex.site.as_mut().unwrap();
        site.is_conquered = true;
        site.owner = Some(owner);
    }

    state.players[0].position = Some(towers[0]);
    state.players[0].pure_mana.clear();
    state.current_player_index = 3;
    state.turn_order = state.players.iter().map(|p| p.id.clone()).collect();
    let mut undo = UndoStack::new();
    step_matching(&mut state, &mut undo, 3, |a| {
        matches!(
            a,
            A::PlayCardSideways {
                sideways_as: SidewaysAs::Move,
                ..
            }
        )
    });
    step(&mut state, &mut undo, 3, &A::EndTurn);

    let gold_tokens = state.players[0]
        .pure_mana
        .iter()
        .filter(|t| t.color == ManaColor::Gold)
        .count();
    assert_eq!(gold_tokens, 1);
}

#[test]
fn control_conquer_and_hold_team_ally_keep_grants_hand_limit_bonus() {
    // Matched parity control: in the exact same 4P Team Conquer and Hold setup, P0 owning
    // keeps[0] and ending turn on ally P1's keeps[1] DOES receive +1 hand limit (draws 6).
    let (mut state, _, keeps) = setup_conquer_and_hold_4p_teams_sites();
    let p0_id = state.players[0].id.clone();
    let p1_id = state.players[1].id.clone();

    for (coord, owner) in [(keeps[0], p0_id.clone()), (keeps[1], p1_id.clone())] {
        let hex = state.map.hexes.get_mut(&coord.key()).unwrap();
        hex.enemies.clear();
        hex.shield_tokens = vec![owner.clone()];
        let site = hex.site.as_mut().unwrap();
        site.is_conquered = true;
        site.owner = Some(owner);
    }

    state.players[0].position = Some(keeps[1]);
    state.current_player_index = 0;
    state.turn_order = state.players.iter().map(|p| p.id.clone()).collect();
    let mut undo = UndoStack::new();
    step_matching(&mut state, &mut undo, 0, |a| {
        matches!(
            a,
            A::PlayCardSideways {
                sideways_as: SidewaysAs::Move,
                ..
            }
        )
    });
    step(&mut state, &mut undo, 0, &A::EndTurn);

    assert_eq!(
        state.players[0].hand.len(),
        6,
        "Allied Keep already grants +1 hand limit for P0's own conquered Keep"
    );
}

// =============================================================================
// DEFECT 4: CrystalRoll Gold die at maxed crystals (3/3/3/3) grants +1 Fame
// =============================================================================

/// Set up a solo game in PlayerTurns with a deferred `SiteReward::CrystalRoll { count: 1 }`
/// queued from combat, ready to resolve on `EndTurn`, with `rng` pinned to `target_roll`.
/// Note: `injected` crystals, fame, deferred reward, and RNG state; `apply_checked_action` drives EndTurn.
fn run_single_crystal_roll_end_turn(
    crystals: (u8, u8, u8, u8),
    target_roll: u32,
) -> (GameState, UndoStack) {
    let config = get_scenario(SCENARIO_SOLO_CONQUEST).unwrap();
    let mut state =
        create_solo_game_with_scenario(101, Hero::Arythea, config, SCENARIO_SOLO_CONQUEST);
    place_initial_tiles(&mut state);
    state.round_phase = RoundPhase::PlayerTurns;
    state.turn_order = vec![state.players[0].id.clone()];
    state.current_player_index = 0;

    let p = &mut state.players[0];
    p.fame = 2; // 1 Fame below Level 2 threshold (3)
    p.level = 1;
    p.crystals.red = crystals.0;
    p.crystals.blue = crystals.1;
    p.crystals.green = crystals.2;
    p.crystals.white = crystals.3;
    p.pending
        .deferred
        .push(DeferredPending::Rewards([SiteReward::CrystalRoll { count: 1 }].into()));

    let mut undo = UndoStack::new();
    step_matching(&mut state, &mut undo, 0, |a| {
        matches!(
            a,
            A::PlayCardSideways {
                sideways_as: SidewaysAs::Move,
                ..
            }
        )
    });
    // Pin RNG right before EndTurn resolves the single CrystalRoll die.
    state.rng = find_rng_seed_for_roll(target_roll);
    step(&mut state, &mut undo, 0, &A::EndTurn);
    (state, undo)
}

#[test]
fn crystal_roll_gold_die_at_max_crystals_grants_no_fame() {
    // Rulebook line 836 (End of Turn step 5a):
    // "Crystals - add them to your Inventory (unless you already have 3 of that color - then
    // nothing happens). If you gained any random crystals, roll a die for each reward to
    // determine which color you receive. If black is rolled, you gain 1 Fame instead. If gold
    // is rolled, you may choose the color."
    // Rolling Gold (4) when all 4 crystal colors are at 3/3/3/3 must grant 0 Fame (and no Level Up).
    let (state, _undo) = run_single_crystal_roll_end_turn((3, 3, 3, 3), 4);
    assert_eq!(
        state.players[0].fame, 2,
        "Gold crystal roll at 3/3/3/3 crystals must NOT award +1 Fame (only Black awards +1 Fame)"
    );
    assert_eq!(
        state.players[0].level, 1,
        "Gold crystal roll at 3/3/3/3 crystals must NOT trigger a spurious Level 2 level-up"
    );
}

#[test]
fn control_crystal_roll_gold_die_with_open_slot_grants_crystal_no_fame() {
    // Matched control changing ONE variable: crystals.white = 2 instead of 3.
    let (mut state, mut undo) = run_single_crystal_roll_end_turn((3, 3, 3, 2), 4);
    step(
        &mut state,
        &mut undo,
        0,
        &A::ResolveCrystalRollColor {
            color: BasicManaColor::White,
        },
    );
    assert_eq!(state.players[0].crystals.white, 3);
    assert_eq!(state.players[0].fame, 2);
    assert_eq!(state.players[0].level, 1);
}

#[test]
fn control_crystal_roll_basic_die_at_max_crystals_grants_no_fame() {
    // Matched control changing ONE variable: rolling Red (0) instead of Gold (4) at 3/3/3/3.
    let (state, _undo) = run_single_crystal_roll_end_turn((3, 3, 3, 3), 0);
    assert_eq!(state.players[0].fame, 2);
    assert_eq!(state.players[0].level, 1);
    assert!(state.players[0].pure_mana.is_empty());
}

#[test]
fn control_crystal_roll_black_die_at_max_crystals_grants_one_fame() {
    // Matched control changing ONE variable: rolling Black (5) instead of Gold (4) at 3/3/3/3.
    let (state, _undo) = run_single_crystal_roll_end_turn((3, 3, 3, 3), 5);
    assert_eq!(state.players[0].fame, 3);
    assert_eq!(state.players[0].level, 2);
}

// =============================================================================
// CLEAN CONTROLS: Other Rotation 2 progression invariants verified to hold
// =============================================================================

#[test]
fn control_keep_and_city_hand_limit_uses_max_not_sum() {
    // Rulebook lines 152, 875-877: adjacent to owned Keep (+1) AND leader of conquered City (+2)
    // uses max(1, 2) = +2 (draw 7), NOT 1 + 2 = +3 (draw 8).
    let config = get_scenario(SCENARIO_SOLO_CONQUEST).unwrap();
    let mut state =
        create_solo_game_with_scenario(7, Hero::Arythea, config, SCENARIO_SOLO_CONQUEST);
    place_initial_tiles(&mut state);
    state.round_phase = RoundPhase::PlayerTurns;
    state.turn_order = vec![state.players[0].id.clone()];
    state.current_player_index = 0;

    let p0_id = state.players[0].id.clone();
    let pos = state.players[0].position.unwrap();
    let neighbors = pos.neighbors();
    // Place owned conquered Keep on neighbor[0] and leader conquered City on neighbor[1].
    let keep_coord = neighbors[0];
    let city_coord = neighbors[1];
    state.map.hexes.insert(
        keep_coord.key(),
        HexState {
            coord: keep_coord,
            terrain: Terrain::Hills,
            tile_id: TileId::StartingA,
            site: Some(Site {
                site_type: SiteType::Keep,
                owner: Some(p0_id.clone()),
                is_conquered: true,
                is_burned: false,
                is_secret: false,
                city_color: None,
                mine_color: None,
                deep_mine_colors: None,
            }),
            rampaging_enemies: ArrayVec::new(),
            enemies: ArrayVec::new(),
            ruins_token: None,
            shield_tokens: vec![p0_id.clone()],
        },
    );
    state.map.hexes.insert(
        city_coord.key(),
        HexState {
            coord: city_coord,
            terrain: Terrain::Plains,
            tile_id: TileId::Core5GreenCity,
            site: Some(Site {
                site_type: SiteType::City,
                owner: Some(p0_id.clone()),
                is_conquered: true,
                is_burned: false,
                is_secret: false,
                city_color: Some(BasicManaColor::Green),
                mine_color: None,
                deep_mine_colors: None,
            }),
            rampaging_enemies: ArrayVec::new(),
            enemies: ArrayVec::new(),
            ruins_token: None,
            shield_tokens: vec![p0_id],
        },
    );

    let mut undo = UndoStack::new();
    step_matching(&mut state, &mut undo, 0, |a| {
        matches!(
            a,
            A::PlayCardSideways {
                sideways_as: SidewaysAs::Move,
                ..
            }
        )
    });
    step(&mut state, &mut undo, 0, &A::EndTurn);
    assert_eq!(state.players[0].hand.len(), 7);
}

#[test]
fn control_planning_tactic_checks_hand_after_glade_wound_removal() {
    // Planning tactic (+1 hand limit if >= 2 cards remain in hand before draw):
    // Hand starts as [March, March, Wound]; playing 1 March leaves [March, Wound] (2 cards).
    // On Plains -> Planning grants +1 (draws to 6).
    // On Magical Glade -> Glade removes Wound first leaving [March] (1 card) -> draws to 5.
    for (on_glade, expected_hand) in [(false, 6usize), (true, 5usize)] {
        let config = get_scenario(SCENARIO_SOLO_CONQUEST).unwrap();
        let mut state =
            create_solo_game_with_scenario(13, Hero::Arythea, config, SCENARIO_SOLO_CONQUEST);
        place_initial_tiles(&mut state);
        state.round_phase = RoundPhase::PlayerTurns;
        state.turn_order = vec![state.players[0].id.clone()];
        state.current_player_index = 0;

        let pos = state.players[0].position.unwrap();
        if on_glade {
            state.map.hexes.get_mut(&pos.key()).unwrap().site = Some(Site {
                site_type: SiteType::MagicalGlade,
                owner: None,
                is_conquered: false,
                is_burned: false,
                is_secret: false,
                city_color: None,
                mine_color: None,
                deep_mine_colors: None,
            });
        }
        state.players[0].selected_tactic = Some(TacticId::from(TACTIC_PLANNING));
        state.players[0].hand = vec![
            CardId::from(CARD_MARCH),
            CardId::from(CARD_MARCH),
            CardId::from(CARD_WOUND),
        ];

        let mut undo = UndoStack::new();
        step_matching(&mut state, &mut undo, 0, |a| {
            matches!(a, A::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_MARCH)
        });
        step(&mut state, &mut undo, 0, &A::EndTurn);
        assert_eq!(state.players[0].hand.len(), expected_hand);
    }
}

#[test]
fn control_mid_reward_black_crystal_roll_unlocks_command_slot_before_unit_reward() {
    // Player at Level 2 (Fame 7, 1/1 unit slot occupied) resolves deferred
    // [CrystalRoll(1) -> Black (+1 Fame -> Level 3, 2 command slots), Unit].
    // process_level_ups runs between rewards so SelectReward (direct recruit) is legal.
    let config = get_scenario(SCENARIO_SOLO_CONQUEST).unwrap();
    let mut state =
        create_solo_game_with_scenario(19, Hero::Arythea, config, SCENARIO_SOLO_CONQUEST);
    place_initial_tiles(&mut state);
    state.round_phase = RoundPhase::PlayerTurns;
    state.turn_order = vec![state.players[0].id.clone()];
    state.current_player_index = 0;

    let inst_id = UnitInstanceId::from(format!("unit_{}", state.next_instance_counter));
    state.next_instance_counter += 1;
    let p = &mut state.players[0];
    p.fame = 7;
    p.level = 2;
    p.command_tokens = 1;
    p.units.push(PlayerUnit {
        instance_id: inst_id,
        unit_id: UnitId::from(UNIT_PEASANTS),
        level: 1,
        state: UnitState::Ready,
        wounded: false,
        poisoned: false,
        used_resistance_this_combat: false,
        used_ability_indices: Vec::new(),
        mana_token: None,
    });
    p.pending.deferred.push(DeferredPending::Rewards(
        [SiteReward::CrystalRoll { count: 1 }, SiteReward::Unit].into(),
    ));
    state.offers.units = vec![UnitId::from(UNIT_HERBALIST)];

    let mut undo = UndoStack::new();
    step_matching(&mut state, &mut undo, 0, |a| {
        matches!(
            a,
            A::PlayCardSideways {
                sideways_as: SidewaysAs::Move,
                ..
            }
        )
    });
    state.rng = find_rng_seed_for_roll(5); // Black die -> +1 Fame -> Fame 8 -> Level 3
    step(&mut state, &mut undo, 0, &A::EndTurn);

    assert_eq!(state.players[0].level, 3);
    assert_eq!(state.players[0].command_tokens, 2);
    // Direct SelectReward (without disbanding Peasants) must be legal!
    step_matching(&mut state, &mut undo, 0, |a| {
        matches!(a, A::SelectReward { unit_id: Some(uid), .. } if uid.as_str() == UNIT_HERBALIST)
    });
    assert_eq!(state.players[0].units.len(), 2);
}

#[test]
fn control_volkare_solo_two_even_level_ups_and_common_pool_auto_lowest_aa() {
    // Volkare's Return 1P: crossing Level 1 -> Level 4 in one turn (Level 2 + Level 4)
    // adds a skill from volkare.extra_hero_skills to offers.common_skills after Level 2 pick;
    // picking that Volkare skill from common pool on Level 4 auto-takes the lowest AA and
    // replenishes the top of offers.advanced_actions.
    let config = get_scenario(SCENARIO_VOLKARES_RETURN_1P).unwrap();
    let mut state = create_solo_game_with_scenario(
        77,
        Hero::Arythea,
        config,
        SCENARIO_VOLKARES_RETURN_1P,
    );
    place_initial_tiles(&mut state);
    let mut undo = UndoStack::new();

    step(
        &mut state,
        &mut undo,
        0,
        &A::SelectTactic {
            tactic_id: TacticId::from(TACTIC_EARLY_BIRD),
        },
    );
    let extra_before = state.volkare.as_ref().unwrap().extra_hero_skills.len();
    assert!(extra_before >= 2);
    state.players[0].fame = 15; // Crosses Level 2, 3, and 4 at EndTurn.

    step_matching(&mut state, &mut undo, 0, |a| {
        matches!(
            a,
            A::PlayCardSideways {
                sideways_as: SidewaysAs::Move,
                ..
            }
        )
    });
    step(&mut state, &mut undo, 0, &A::EndTurn);

    // Level 2 pick: choose drawn skill 0 -> adds 1 unchosen Arythea skill + 1 Volkare skill.
    step(
        &mut state,
        &mut undo,
        0,
        &A::ChooseLevelUpSkill {
            skill_index: 0,
            from_common_pool: false,
        },
    );
    assert_eq!(
        state.volkare.as_ref().unwrap().extra_hero_skills.len(),
        extra_before - 1
    );
    let chosen_aa_l2 = state.offers.advanced_actions[0].clone();
    step(
        &mut state,
        &mut undo,
        0,
        &A::ChooseLevelUpAdvancedAction {
            advanced_action_id: chosen_aa_l2,
        },
    );

    // Level 4 pick: take the Volkare skill from common_skills (forced lowest AA!).
    let lowest_aa_before = state.offers.advanced_actions.last().unwrap().clone();
    let deck_top_before = state.decks.advanced_action_deck[0].clone();
    step_matching(&mut state, &mut undo, 0, |a| {
        matches!(
            a,
            A::ChooseLevelUpSkill {
                from_common_pool: true,
                ..
            }
        )
    });
    assert_eq!(
        state.volkare.as_ref().unwrap().extra_hero_skills.len(),
        extra_before - 2
    );
    // Lowest AA was gained (and placed on top of deck before draw-up), top of offer replenished.
    assert_eq!(state.offers.advanced_actions[0], deck_top_before);
    assert!(
        state.players[0].hand.contains(&lowest_aa_before)
            || state.players[0].deck.contains(&lowest_aa_before)
    );
}

#[test]
fn control_action_upgrades_dual_color_matching_and_deck_conservation() {
    // 2P Full Conquest with Action Upgrades enabled at end of Round 2 (non-final Night):
    // dual-color Power of Crystals (Green/Blue) matches both Green March and Blue Stamina;
    // unpicked displayed AAs return to bottom of decks.advanced_action_deck.
    let mut config = get_scenario(SCENARIO_FULL_CONQUEST_2P).unwrap();
    config.action_upgrades_enabled = true;
    let mut state = create_multiplayer_game(
        55,
        &[Hero::Arythea, Hero::Tovak],
        config,
        SCENARIO_FULL_CONQUEST_2P,
    );
    place_initial_tiles(&mut state);
    state.round = 2;
    state.time_of_day = TimeOfDay::Night;
    state.round_phase = RoundPhase::PlayerTurns;
    state.turn_order = vec![state.players[0].id.clone(), state.players[1].id.clone()];
    state.current_player_index = 1;
    state.players[0].selected_tactic = Some(TacticId::from(TACTIC_FROM_THE_DUSK));
    state.players[1].selected_tactic = Some(TacticId::from(TACTIC_SPARING_POWER));
    state.end_of_round_announced_by = Some(state.players[0].id.clone());
    state.players_with_final_turn = vec![state.players[1].id.clone()];
    // Put Power of Crystals at top of AA deck so it appears in Action Upgrades display
    // (after 1 card replenishes the main AA offer).
    state
        .decks
        .advanced_action_deck
        .retain(|c| c.as_str() != CARD_POWER_OF_CRYSTALS);
    state
        .decks
        .advanced_action_deck
        .insert(1, CardId::from(CARD_POWER_OF_CRYSTALS));

    let mut undo = UndoStack::new();
    step_matching(&mut state, &mut undo, 1, |a| {
        matches!(
            a,
            A::PlayCardSideways {
                sideways_as: SidewaysAs::Move,
                ..
            }
        )
    });
    step(&mut state, &mut undo, 1, &A::EndTurn);

    let au = state
        .pending_action_upgrades
        .as_ref()
        .expect("Action Upgrades must trigger at end of non-final Night Round 2");
    assert_eq!(au.displayed_aas.len(), 3); // 2 players + 1
    let poc_idx = au
        .displayed_aas
        .iter()
        .position(|c| c.as_str() == CARD_POWER_OF_CRYSTALS)
        .expect("Power of Crystals must be in Action Upgrades display");

    // First picker (P1 — tied score/fame, later in turn_order) picks Power of Crystals,
    // and can throw away either Green March or Blue Stamina.
    let first_picker_id = au.remaining_pick_order[0].clone();
    let first_idx = state
        .players
        .iter()
        .position(|p| p.id == first_picker_id)
        .unwrap();
    let owned_before = owned_player_cards(&state.players[first_idx]).count();
    step(
        &mut state,
        &mut undo,
        first_idx,
        &A::ResolveActionUpgrades {
            action: ActionUpgradesAction::PickAdvancedAction { aa_index: poc_idx },
        },
    );
    let throwable = match state.players[first_idx].pending.active {
        Some(mk_types::pending::ActivePending::ActionUpgrades(ref p)) => p.throwable_cards.clone(),
        _ => panic!("Expected ActionUpgrades SelectThrowAwayCard"),
    };
    let legal_throws = enumerate_legal_actions_with_undo(&state, first_idx, &undo).actions;
    let can_throw_march = legal_throws.iter().any(|a| {
        matches!(
            a,
            A::ResolveActionUpgrades {
                action: ActionUpgradesAction::ThrowAwayCard { card_index }
            } if throwable[*card_index].as_str() == CARD_MARCH
        )
    });
    let can_throw_stamina = legal_throws.iter().any(|a| {
        matches!(
            a,
            A::ResolveActionUpgrades {
                action: ActionUpgradesAction::ThrowAwayCard { card_index }
            } if throwable[*card_index].as_str() == CARD_STAMINA
        )
    });
    assert!(
        can_throw_march && can_throw_stamina,
        "Dual-color Power of Crystals (Green/Blue) must match both March (Green) and Stamina (Blue)"
    );

    // Throw away March, then second picker skips.
    let march_throw = legal_throws
        .into_iter()
        .find(|a| {
            matches!(
                a,
                A::ResolveActionUpgrades {
                    action: ActionUpgradesAction::ThrowAwayCard { card_index }
                } if throwable[*card_index].as_str() == CARD_MARCH
            )
        })
        .unwrap();
    step(&mut state, &mut undo, first_idx, &march_throw);
    let second_idx = 1 - first_idx;
    let remaining_aas = state
        .pending_action_upgrades
        .as_ref()
        .unwrap()
        .displayed_aas
        .clone();
    step(
        &mut state,
        &mut undo,
        second_idx,
        &A::ResolveActionUpgrades {
            action: ActionUpgradesAction::Skip,
        },
    );

    assert!(state.pending_action_upgrades.is_none());
    assert_eq!(state.round, 3);
    assert_eq!(owned_player_cards(&state.players[first_idx]).count(), owned_before);
    assert!(owned_player_cards(&state.players[first_idx])
        .any(|c| c.as_str() == CARD_POWER_OF_CRYSTALS));
    // Unpicked displayed AAs returned to the bottom of decks.advanced_action_deck.
    let tail = &state.decks.advanced_action_deck
        [state.decks.advanced_action_deck.len() - remaining_aas.len()..];
    assert_eq!(tail, remaining_aas.as_slice());
}
