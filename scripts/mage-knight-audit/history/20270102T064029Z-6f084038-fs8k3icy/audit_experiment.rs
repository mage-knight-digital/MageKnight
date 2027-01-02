// Rotation 2 adversarial correctness experiment — topic: conservation.
// Standalone integration test outside the checkout; uses only exported mk_data constants
// and checked public mk_engine APIs.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use mk_data::cards::{
    CARD_BANNER_OF_COMMAND, CARD_BANNER_OF_COURAGE, CARD_BANNER_OF_GLORY,
    CARD_HORN_OF_WRATH, CARD_MARCH, CARD_MYSTERIOUS_BOX, CARD_PROMISE, CARD_RAGE, CARD_RUBY_RING,
    CARD_SHIELD_OF_THE_FALLEN_KINGS, CARD_STAMINA, CARD_SWIFTNESS, CARD_SWORD_OF_JUSTICE,
    CARD_WOLFHAWK_TIRELESSNESS, CARD_WOUND,
};
use mk_data::levels::get_level_stats;
use mk_data::scenarios::{
    apply_higher_level_variant, dungeon_lords_2p, full_conquest_2p, solo_conquest,
    volkares_return_1p, SCENARIO_DUNGEON_LORDS_2P, SCENARIO_FULL_CONQUEST_2P,
    SCENARIO_SOLO_CONQUEST, SCENARIO_VOLKARES_RETURN_1P,
};
use mk_data::skills::SKILL_NOROWAS_BONDS_OF_LOYALTY;
use mk_data::tactics::{TACTIC_EARLY_BIRD, TACTIC_GREAT_START, TACTIC_MANA_SEARCH};
use mk_data::units::get_unit;
use mk_engine::action_pipeline::{apply_checked_action, CheckedApplyError};
use mk_engine::legal_actions::{
    enumerate_legal_actions_with_undo, explore::open_frontier_tile_slots, interactive_player_id,
};
use mk_engine::setup::{
    create_multiplayer_game, create_solo_game, create_solo_game_with_scenario, place_initial_tiles,
};
use mk_engine::undo::UndoStack;
use mk_types::enums::{
    Hero, PvpArtifactLocation, PvpCombatPhase, PvpDefenderAttendance,
    PvpSubPhase, RoundPhase, SidewaysAs, SiteType, Terrain, TimeOfDay,
};
use mk_types::hex::HexCoord;
use mk_types::ids::CardId;
use mk_types::legal_action::{
    HigherLevelDraftAction, LegalAction as A, VolkareAttackDecision,
};
use mk_types::modifier::ModifierEffect;
use mk_types::pending::{ActivePending, LevelUpRewardPhase};
use mk_types::state::{GameState, MysteriousBoxUsage, PlayerFlags, PlayerState};

// =============================================================================
// Shared checked-action helpers
// =============================================================================

fn apply_checked(state: &mut GameState, undo: &mut UndoStack, player_idx: usize, action: &A) {
    let epoch = state.action_epoch;
    apply_checked_action(state, undo, player_idx, action, epoch).unwrap_or_else(|e| {
        panic!("checked action {action:?} for player {player_idx} failed: {e:?}")
    });
}

fn apply_first(
    state: &mut GameState,
    undo: &mut UndoStack,
    player_idx: usize,
    pred: impl Fn(&A) -> bool,
) -> A {
    let menu = enumerate_legal_actions_with_undo(state, player_idx, undo);
    let action = menu
        .actions
        .into_iter()
        .find(&pred)
        .unwrap_or_else(|| {
            let all = enumerate_legal_actions_with_undo(state, player_idx, undo).actions;
            panic!("matching action not found for player {player_idx}; legal={all:?}")
        });
    apply_checked_action(state, undo, player_idx, &action, menu.epoch).unwrap_or_else(|e| {
        panic!("apply_first failed on {action:?} for player {player_idx}: {e:?}")
    });
    action
}

fn effective_command_slots(player: &PlayerState) -> usize {
    let level_slots = get_level_stats(player.level).command_slots as usize;
    let banner_of_command_slots = player
        .attached_banners
        .iter()
        .filter(|b| b.banner_id.as_str() == CARD_BANNER_OF_COMMAND)
        .count();
    let bonds_slot = usize::from(
        player
            .skills
            .iter()
            .any(|s| s.as_str() == SKILL_NOROWAS_BONDS_OF_LOYALTY),
    );
    level_slots + banner_of_command_slots + bonds_slot
}

fn select_2p_tactics_p0_first(state: &mut GameState, undo: &mut UndoStack) {
    for _ in 0..2 {
        let selector_id = interactive_player_id(state)
            .expect("tactic selector")
            .clone();
        let selector_idx = state
            .players
            .iter()
            .position(|p| p.id == selector_id)
            .unwrap();
        let tactic_id = if selector_idx == 0 {
            TACTIC_EARLY_BIRD
        } else {
            TACTIC_GREAT_START
        };
        apply_checked(
            state,
            undo,
            selector_idx,
            &A::SelectTactic {
                tactic_id: tactic_id.into(),
            },
        );
    }
}

fn start_solo_first_recon(seed: u32, hero: Hero, tactic_id: &str) -> (GameState, UndoStack) {
    let mut state = create_solo_game(seed, hero);
    place_initial_tiles(&mut state);
    let mut undo = UndoStack::new();
    apply_checked(
        &mut state,
        &mut undo,
        0,
        &A::SelectTactic {
            tactic_id: tactic_id.into(),
        },
    );
    (state, undo)
}

/// Complete all pending pre-game level-up skill picks and HigherLevelDraft cleanly via
/// `apply_checked_action`, optionally purchasing a specific artifact and/or up to `buy_units`
/// units during draft. Returns `false` if the requested artifact or unit count wasn't available.
fn finish_pregame_higher_level_for_player(
    state: &mut GameState,
    undo: &mut UndoStack,
    player_idx: usize,
    wanted_artifact: Option<&str>,
    buy_units: usize,
) -> bool {
    let mut bought_artifact = wanted_artifact.is_none();
    let mut units_bought = 0usize;

    for _ in 0..40 {
        match state.players[player_idx].pending.active.clone() {
            Some(ActivePending::LevelUpReward(reward)) => match reward.phase {
                LevelUpRewardPhase::SelectSkill => {
                    apply_first(state, undo, player_idx, |a| {
                        matches!(a, A::ChooseLevelUpSkill { .. })
                    });
                }
                LevelUpRewardPhase::SelectAdvancedAction => {
                    apply_first(state, undo, player_idx, |a| {
                        matches!(a, A::ChooseLevelUpAdvancedAction { .. })
                    });
                }
            },
            Some(ActivePending::HigherLevelDraft(draft)) => {
                if draft.free_aas_remaining > 0 && !draft.drawn_aas.is_empty() {
                    apply_checked(
                        state,
                        undo,
                        player_idx,
                        &A::ResolveHigherLevelDraft {
                            action: HigherLevelDraftAction::ClaimFreeAdvancedAction { index: 0 },
                        },
                    );
                    continue;
                }
                if !bought_artifact {
                    if let Some(target_art) = wanted_artifact {
                        if let Some(idx) = draft
                            .drawn_artifacts
                            .iter()
                            .position(|c| c.as_str() == target_art)
                        {
                            let action = A::ResolveHigherLevelDraft {
                                action: HigherLevelDraftAction::BuyArtifact { index: idx },
                            };
                            let legal = enumerate_legal_actions_with_undo(state, player_idx, undo);
                            if !legal.actions.contains(&action) {
                                return false;
                            }
                            apply_checked(state, undo, player_idx, &action);
                            bought_artifact = true;
                            continue;
                        } else {
                            return false;
                        }
                    }
                }
                if units_bought < buy_units {
                    // Prefer cheapest affordable unit in drawn_units.
                    let cheapest = draft
                        .drawn_units
                        .iter()
                        .enumerate()
                        .filter_map(|(i, uid)| {
                            get_unit(uid.as_str()).map(|def| (i, def.influence_cost))
                        })
                        .min_by_key(|&(_, cost)| cost);
                    if let Some((idx, _)) = cheapest {
                        let action = A::ResolveHigherLevelDraft {
                            action: HigherLevelDraftAction::BuyUnit { index: idx },
                        };
                        let legal = enumerate_legal_actions_with_undo(state, player_idx, undo);
                        if legal.actions.contains(&action) {
                            apply_checked(state, undo, player_idx, &action);
                            units_bought += 1;
                            continue;
                        }
                    }
                    return false;
                }
                apply_checked(
                    state,
                    undo,
                    player_idx,
                    &A::ResolveHigherLevelDraft {
                        action: HigherLevelDraftAction::Finish,
                    },
                );
                return bought_artifact && units_bought == buy_units;
            }
            _ => break,
        }
    }
    bought_artifact && units_bought == buy_units
}

/// Pure `from_setup` Solo Conquest + HigherLevelDraft (Level 6) helper finding a seed where:
/// - player buys `wanted_artifact` and `buy_units` units during draft,
/// - `wanted_artifact` lands in Turn-1 opening hand,
/// - optional `required_top_artifact` sits at `state.decks.artifact_deck[0]` after draft Finish,
/// - optional `extra_hand_pred` holds on Turn-1 opening hand.
fn try_apply_move_to(
    state: &mut GameState,
    undo: &mut UndoStack,
    player_idx: usize,
    target: HexCoord,
) -> bool {
    let menu = enumerate_legal_actions_with_undo(state, player_idx, undo);
    if let Some(action) = menu
        .actions
        .into_iter()
        .find(|a| matches!(a, A::Move { target: t, .. } if *t == target))
    {
        apply_checked_action(state, undo, player_idx, &action, menu.epoch).unwrap();
        true
    } else {
        false
    }
}

fn find_solo_conquest_higher_level_seed(
    seed_range: std::ops::Range<u32>,
    wanted_artifact: &str,
    buy_units: usize,
    required_top_artifact: Option<&str>,
    extra_hand_pred: impl Fn(&[CardId]) -> bool,
) -> (u32, GameState, UndoStack) {
    for seed in seed_range {
        let mut cfg = solo_conquest();
        apply_higher_level_variant(&mut cfg, 6, None).unwrap();
        let mut state =
            create_solo_game_with_scenario(seed, Hero::Tovak, cfg, SCENARIO_SOLO_CONQUEST);
        place_initial_tiles(&mut state);
        let mut undo = UndoStack::new();
        if !finish_pregame_higher_level_for_player(
            &mut state,
            &mut undo,
            0,
            Some(wanted_artifact),
            buy_units,
        ) {
            continue;
        }
        if !state.players[0]
            .hand
            .iter()
            .any(|c| c.as_str() == wanted_artifact)
        {
            continue;
        }
        if !extra_hand_pred(&state.players[0].hand) {
            continue;
        }
        if let Some(top) = required_top_artifact {
            if state.decks.artifact_deck.first().map(|c| c.as_str()) != Some(top) {
                continue;
            }
        }
        apply_checked(
            &mut state,
            &mut undo,
            0,
            &A::SelectTactic {
                tactic_id: TACTIC_GREAT_START.into(),
            },
        );
        return (seed, state, undo);
    }
    panic!(
        "no Solo Conquest L6 HigherLevelDraft seed matched wanted_artifact={wanted_artifact}, buy_units={buy_units}, top={required_top_artifact:?}"
    );
}

/// Shortest passable path (BFS on current revealed map hexes) from `start` to any hex matching `goal`.
fn bfs_path(
    state: &GameState,
    start: HexCoord,
    goal: impl Fn(&mk_types::state::HexState) -> bool,
) -> Option<Vec<HexCoord>> {
    let mut visited = BTreeSet::new();
    let mut parent: BTreeMap<HexCoord, HexCoord> = BTreeMap::new();
    let mut queue = VecDeque::new();
    visited.insert(start);
    queue.push_back(start);
    let mut target = None;

    while let Some(cur) = queue.pop_front() {
        if cur != start {
            if let Some(hex) = state.map.hexes.get(&cur.key()) {
                if goal(hex) {
                    target = Some(cur);
                    break;
                }
            }
        }
        for nb in cur.neighbors() {
            if visited.contains(&nb) {
                continue;
            }
            let Some(hex) = state.map.hexes.get(&nb.key()) else {
                continue;
            };
            if matches!(hex.terrain, Terrain::Mountain | Terrain::Lake | Terrain::Ocean) {
                continue;
            }
            if !hex.rampaging_enemies.is_empty() {
                continue;
            }
            let provokes = cur.neighbors().into_iter().any(|r| {
                r.distance(nb) == 1
                    && state
                        .map
                        .hexes
                        .get(&r.key())
                        .is_some_and(|rh| !rh.rampaging_enemies.is_empty())
            });
            if provokes {
                continue;
            }
            if hex.site.as_ref().is_some_and(|s| {
                matches!(s.site_type, SiteType::Keep | SiteType::MageTower | SiteType::City)
                    && !s.is_conquered
            }) {
                continue;
            }
            visited.insert(nb);
            parent.insert(nb, cur);
            queue.push_back(nb);
        }
    }

    let mut cur = target?;
    let mut path = vec![cur];
    while let Some(&prev) = parent.get(&cur) {
        if prev == start {
            break;
        }
        path.push(prev);
        cur = prev;
    }
    path.reverse();
    Some(path)
}

/// Generate move points using pure checked plays (`March`, `Stamina`, `Swiftness`, then sideways Move)
/// without playing `preserve_card`, until `move_points >= needed` or no more legal Move cards remain.
fn generate_move_points(
    state: &mut GameState,
    undo: &mut UndoStack,
    player_idx: usize,
    needed: u32,
    preserve_card: Option<&str>,
) -> bool {
    let preferred_basic = [CARD_STAMINA, CARD_MARCH, CARD_SWIFTNESS];
    for _ in 0..12 {
        if state.players[player_idx].move_points >= needed {
            return true;
        }
        let menu = enumerate_legal_actions_with_undo(state, player_idx, undo);
        let basic_move = preferred_basic.iter().find_map(|&cid| {
            if preserve_card == Some(cid) {
                return None;
            }
            menu.actions
                .iter()
                .find(|a| matches!(a, A::PlayCardBasic { card_id, .. } if card_id.as_str() == cid))
                .cloned()
        });
        let chosen = basic_move.or_else(|| {
            menu.actions
                .iter()
                .find(|a| {
                    matches!(
                        a,
                        A::PlayCardSideways { card_id, sideways_as: SidewaysAs::Move, .. }
                            if preserve_card != Some(card_id.as_str())
                    )
                })
                .cloned()
        });
        let Some(action) = chosen else {
            break;
        };
        apply_checked(state, undo, player_idx, &action);
    }
    state.players[player_idx].move_points >= needed
}

fn generate_one_more_move_card(
    state: &mut GameState,
    undo: &mut UndoStack,
    player_idx: usize,
    preserve_card: Option<&str>,
) -> bool {
    let target = state.players[player_idx].move_points + 1;
    generate_move_points(state, undo, player_idx, target, preserve_card)
}

/// Pure `from_setup` Volkare's Return (1p, Level 6 HigherLevelDraft) state paused right at
/// `ActivePending::VolkareAttack` after Volkare attacks Player 0 on Turn 1, with `wanted_artifact`
/// in Player 0's hand and (when `require_box_powered_legal`) `CARD_MYSTERIOUS_BOX`'s top revealed
/// artifact having a combat-legal Powered effect in `RangedSiege`.
fn find_volkare_attack_from_setup(
    wanted_artifact: &str,
    require_box_powered_legal: bool,
) -> (u32, GameState, UndoStack) {
    let combat_powered_artifacts = [
        CARD_RUBY_RING,
        CARD_HORN_OF_WRATH,
        CARD_SHIELD_OF_THE_FALLEN_KINGS,
        CARD_SWORD_OF_JUSTICE,
        CARD_BANNER_OF_GLORY,
    ];
    for seed in 1..1500 {
        let mut cfg = volkares_return_1p();
        apply_higher_level_variant(&mut cfg, 6, None).unwrap();
        let mut state = create_solo_game_with_scenario(
            seed,
            Hero::Tovak,
            cfg,
            SCENARIO_VOLKARES_RETURN_1P,
        );
        place_initial_tiles(&mut state);
        let mut undo = UndoStack::new();
        if !finish_pregame_higher_level_for_player(
            &mut state,
            &mut undo,
            0,
            Some(wanted_artifact),
            0,
        ) {
            continue;
        }
        if !state.players[0]
            .hand
            .iter()
            .any(|c| c.as_str() == wanted_artifact)
        {
            continue;
        }
        if require_box_powered_legal {
            let Some(top) = state.decks.artifact_deck.first().map(|c| c.as_str()) else {
                continue;
            };
            if !combat_powered_artifacts.contains(&top) {
                continue;
            }
        }
        // Select Early Bird so player acts first, moves adjacent to Volkare at (1, -3),
        // ends turn while keeping `wanted_artifact` in hand, and Volkare attacks on Turn 1.
        apply_checked(
            &mut state,
            &mut undo,
            0,
            &A::SelectTactic {
                tactic_id: TACTIC_EARLY_BIRD.into(),
            },
        );
        let volkare_pos = state
            .volkare
            .as_ref()
            .and_then(|v| v.position)
            .expect("Volkare spawned");
        let start_pos = state.players[0].position.expect("player pos");
        let Some(path) = bfs_path(&state, start_pos, |h| {
            h.coord.distance(volkare_pos) == 1 && h.coord != volkare_pos
        }) else {
            continue;
        };
        // Play Move cards (preserving `wanted_artifact`) and walk along `path`.
        let mut moved_ok = true;
        for step in &path {
            let mut stepped = false;
            for _ in 0..8 {
                if try_apply_move_to(&mut state, &mut undo, 0, *step) {
                    stepped = true;
                    break;
                }
                if !generate_one_more_move_card(&mut state, &mut undo, 0, Some(wanted_artifact)) {
                    break;
                }
            }
            if !stepped {
                moved_ok = false;
                break;
            }
        }
        if !moved_ok {
            continue;
        }
        if state.combat.is_some() || state.players[0].pending.has_active() {
            continue;
        }
        let menu = enumerate_legal_actions_with_undo(&state, 0, &undo);
        if !menu.actions.contains(&A::EndTurn) {
            continue;
        }
        apply_checked(&mut state, &mut undo, 0, &A::EndTurn);

        // Did Volkare immediately initiate a VolkareAttack against Player 0?
        if matches!(
            state.players[0].pending.active,
            Some(ActivePending::VolkareAttack(_))
        ) && state.players[0]
            .hand
            .iter()
            .any(|c| c.as_str() == wanted_artifact)
        {
            let menu = enumerate_legal_actions_with_undo(&state, 0, &undo);
            if menu.actions.contains(&A::ResolveVolkareAttack {
                decision: VolkareAttackDecision::FaceVolkareLimited,
            }) && menu.actions.contains(&A::ResolveVolkareAttack {
                decision: VolkareAttackDecision::FaceVolkareFullTurn,
            }) {
                return (seed, state, undo);
            }
        }
    }
    panic!(
        "no Volkare's Return L6 from_setup seed reached VolkareAttack holding {wanted_artifact}"
    );
}

/// Pure `from_setup` 2-player PvP state on a shared Village hex where:
/// - Player 0 (Blocker, Level 2 -> `command_tokens == 1`) holds `CARD_MYSTERIOUS_BOX` in hand
///   with a combat-legal Powered artifact on top of `artifact_deck`,
/// - Player 1 (Aggressor) has just initiated PvP against Player 0 and Player 0 is at
///   `PvpCombatPhase::DefenderAttendance`.
fn find_pvp_mysterious_box_attendance_from_setup() -> (u32, GameState, UndoStack) {
    let combat_powered_artifacts = [
        CARD_RUBY_RING,
        CARD_HORN_OF_WRATH,
        CARD_SHIELD_OF_THE_FALLEN_KINGS,
        CARD_SWORD_OF_JUSTICE,
        CARD_BANNER_OF_GLORY,
    ];
    for seed in 1..2500 {
        let mut cfg = full_conquest_2p();
        apply_higher_level_variant(&mut cfg, 6, None).unwrap();
        let mut state = create_multiplayer_game(
            seed,
            &[Hero::Tovak, Hero::Arythea],
            cfg,
            SCENARIO_FULL_CONQUEST_2P,
        );
        place_initial_tiles(&mut state);
        let mut undo = UndoStack::new();
        if !finish_pregame_higher_level_for_player(
            &mut state,
            &mut undo,
            0,
            Some(CARD_MYSTERIOUS_BOX),
            0,
        ) {
            continue;
        }
        if !state.players[0]
            .hand
            .iter()
            .any(|c| c.as_str() == CARD_MYSTERIOUS_BOX)
        {
            continue;
        }
        if !finish_pregame_higher_level_for_player(&mut state, &mut undo, 1, None, 0) {
            continue;
        }
        let Some(top) = state.decks.artifact_deck.first().map(|c| c.as_str()) else {
            continue;
        };
        if !combat_powered_artifacts.contains(&top) {
            continue;
        }

        // Tactics selection: P0 Early Bird (1), P1 Great Start (2).
        select_2p_tactics_p0_first(&mut state, &mut undo);

        // P0 moves 1 step to an adjacent safe non-Portal hex (keeping Mysterious Box in hand) and ends turn.
        let p0_start = state.players[0].position.expect("p0 pos");
        let Some(target_hex) = p0_start.neighbors().into_iter().find(|nb| {
            state.map.hexes.get(&nb.key()).is_some_and(|h| {
                !matches!(h.terrain, Terrain::Mountain | Terrain::Lake | Terrain::Ocean)
                    && h.rampaging_enemies.is_empty()
                    && h.site.as_ref().is_none_or(|s| {
                        !matches!(
                            s.site_type,
                            SiteType::Portal | SiteType::Keep | SiteType::MageTower | SiteType::City
                        )
                    })
            })
        }) else {
            continue;
        };

        // P0 moves to target_hex.
        let mut p0_moved = false;
        for _ in 0..5 {
            if try_apply_move_to(&mut state, &mut undo, 0, target_hex) {
                p0_moved = true;
                break;
            }
            if !generate_one_more_move_card(&mut state, &mut undo, 0, Some(CARD_MYSTERIOUS_BOX)) {
                break;
            }
        }
        if !p0_moved || state.combat.is_some() {
            continue;
        }
        apply_checked(&mut state, &mut undo, 0, &A::EndTurn);

        // P1 moves onto target_hex -> initiates PvP against P0!
        let mut p1_moved = false;
        for _ in 0..5 {
            if try_apply_move_to(&mut state, &mut undo, 1, target_hex) {
                p1_moved = true;
                break;
            }
            if !generate_one_more_move_card(&mut state, &mut undo, 1, None) {
                break;
            }
        }
        if !p1_moved {
            continue;
        }
        if state.pvp_combat.is_none() {
            let menu = enumerate_legal_actions_with_undo(&state, 1, &undo);
            if let Some(init) = menu
                .actions
                .into_iter()
                .find(|a| matches!(a, A::InitiatePvp { .. }))
            {
                apply_checked(&mut state, &mut undo, 1, &init);
            }
        }
        if state
            .pvp_combat
            .as_ref()
            .is_some_and(|pvp| pvp.phase == PvpCombatPhase::DefenderAttendance)
            && state.players[0]
                .hand
                .iter()
                .any(|c| c.as_str() == CARD_MYSTERIOUS_BOX)
        {
            return (seed, state, undo);
        }
    }
    panic!("no Full Conquest 2P L6 seed reached PvP DefenderAttendance with Mysterious Box in hand");
}

// =============================================================================
// 1. ROTATION 1 FOLLOW-UPS & CONSERVATION CONTROLS (pure from_setup)
// =============================================================================

#[test]
fn r2_ctrl_duplicate_cards_hand_order_undo_and_menu() {
    let mut verified_branches = 0usize;

    for hero in [Hero::Tovak, Hero::Arythea] {
        let mut hero_seeds_checked = 0usize;
        for seed in 1..200 {
            let (original, stack) = start_solo_first_recon(seed, hero, TACTIC_GREAT_START);
            let hand = &original.players[0].hand;
            // Find cards that appear >= 2 times in hand.
            let mut counts: BTreeMap<&str, usize> = BTreeMap::new();
            for c in hand {
                *counts.entry(c.as_str()).or_default() += 1;
            }
            let dup_ids: Vec<&str> = counts
                .into_iter()
                .filter_map(|(id, n)| (n >= 2).then_some(id))
                .collect();
            if dup_ids.is_empty() {
                continue;
            }

            let orig_menu = enumerate_legal_actions_with_undo(&original, 0, &stack).actions;
            for dup_id in dup_ids {
                // Collect both legal representative PlayCardBasic (if self-contained) and PlayCardSideways(Move).
                let candidate_actions: Vec<A> = orig_menu
                    .iter()
                    .filter(|a| match a {
                        A::PlayCardSideways {
                            card_id,
                            sideways_as: SidewaysAs::Move,
                            ..
                        } if card_id.as_str() == dup_id => true,
                        A::PlayCardBasic { card_id, .. } if card_id.as_str() == dup_id => true,
                        _ => false,
                    })
                    .cloned()
                    .collect();
                assert!(
                    !candidate_actions.is_empty(),
                    "hero={hero:?} seed={seed} dup={dup_id} had no legal representative"
                );

                for action in candidate_actions {
                    let (mut s, mut u) = (original.clone(), stack.clone());
                    let e = original.action_epoch;
                    apply_checked_action(&mut s, &mut u, 0, &action, e).unwrap();
                    if s.players[0].pending.has_active() {
                        // Only check non-pending plays (or still undo pending plays too!).
                    }
                    assert!(u.can_undo(), "hero={hero:?} seed={seed} action={action:?} must be undoable");
                    apply_checked_action(&mut s, &mut u, 0, &A::Undo, e + 1).unwrap();

                    assert_eq!(s.action_epoch, e + 2);
                    assert_eq!(u.depth(), stack.depth());
                    assert_eq!(s.players[0].hand, original.players[0].hand, "exact hand order drift");
                    assert_eq!(s.players[0].deck, original.players[0].deck);
                    assert_eq!(s.players[0].play_area, original.players[0].play_area);
                    assert_eq!(s.players[0].discard, original.players[0].discard);
                    assert_eq!(s.rng, original.rng);

                    let mut expected = original.clone();
                    expected.action_epoch = e + 2;
                    assert_eq!(
                        serde_json::to_vec(&s).unwrap(),
                        serde_json::to_vec(&expected).unwrap(),
                        "full serialized state drift after undo: hero={hero:?} seed={seed} action={action:?}"
                    );

                    let menu_after = enumerate_legal_actions_with_undo(&s, 0, &u).actions;
                    assert_eq!(
                        menu_after, orig_menu,
                        "legal menu drift after undo: hero={hero:?} seed={seed} action={action:?}"
                    );
                    verified_branches += 1;
                }
            }
            hero_seeds_checked += 1;
            if hero_seeds_checked >= 8 {
                break;
            }
        }
        assert!(hero_seeds_checked >= 8, "not enough duplicate-hand seeds for {hero:?}");
    }
    assert!(verified_branches >= 24);
    println!("Verified {verified_branches} duplicate-card basic/sideways play+undo branches across Tovak and Arythea");
}

#[test]
fn r2_ctrl_tirelessness_next_move_bonus_orders_and_undo() {
    // Pure from_setup Wolfhawk: find a seed with Tirelessness + March + a non-Move playable Basic
    // card (Tranquility or Mana Draw) + another non-Wound card for sideways Move, and a reachable
    // Village to verify sideways Influence preserves the active MovementCardBonus charge.
    let (seed, base_state, base_undo, card_sideways_move, non_move_basic) = (1..800)
        .find_map(|seed| {
            let (s, u) = start_solo_first_recon(seed, Hero::Wolfhawk, TACTIC_GREAT_START);
            let hand = &s.players[0].hand;
            let has_tirelessness = hand.iter().any(|c| c.as_str() == CARD_WOLFHAWK_TIRELESSNESS);
            let has_march = hand.iter().any(|c| c.as_str() == CARD_MARCH);
            let menu = enumerate_legal_actions_with_undo(&s, 0, &u).actions;
            // Pick a legal non-Move, non-pending Basic action card in hand (e.g. Mana Draw).
            let non_move = menu.iter().find_map(|a| match a {
                A::PlayCardBasic { card_id, .. }
                    if card_id.as_str() != CARD_WOLFHAWK_TIRELESSNESS
                        && card_id.as_str() != CARD_MARCH
                        && card_id.as_str() != CARD_STAMINA
                        && card_id.as_str() != CARD_SWIFTNESS
                        && card_id.as_str() != CARD_WOUND =>
                {
                    let mut probe = s.clone();
                    let mut pu = u.clone();
                    let e = probe.action_epoch;
                    apply_checked_action(&mut probe, &mut pu, 0, a, e).ok()?;
                    (probe.players[0].move_points == 0 && !probe.players[0].pending.has_active())
                        .then(|| card_id.clone())
                }
                _ => None,
            })?;
            let sideways_move = hand
                .iter()
                .find(|c| {
                    c.as_str() != CARD_WOLFHAWK_TIRELESSNESS
                        && c.as_str() != CARD_MARCH
                        && *c != &non_move
                        && c.as_str() != CARD_WOUND
                })?
                .clone();
            (has_tirelessness && has_march)
                .then_some((seed, s, u, sideways_move, non_move))
        })
        .expect("Wolfhawk seed with Tirelessness + March + non-Move Basic + sideways Move card");

    // Step 1: Play Tirelessness Basic -> Move 2 + MovementCardBonus { amount: 1, remaining: Some(1) }.
    let (mut after_tire, mut after_tire_undo) = (base_state, base_undo);
    apply_first(&mut after_tire, &mut after_tire_undo, 0, |a| {
        matches!(a, A::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_WOLFHAWK_TIRELESSNESS)
    });
    assert_eq!(after_tire.players[0].move_points, 2);
    let has_one_charge = |s: &GameState| {
        s.active_modifiers.iter().any(|m| {
            matches!(
                m.effect,
                ModifierEffect::MovementCardBonus {
                    amount: 1,
                    remaining: Some(1)
                }
            )
        })
    };
    let has_any_move_bonus = |s: &GameState| {
        s.active_modifiers
            .iter()
            .any(|m| matches!(m.effect, ModifierEffect::MovementCardBonus { .. }))
    };
    assert!(
        has_one_charge(&after_tire),
        "seed {seed}: Tirelessness Basic must install 1-charge bonus"
    );

    // Order A: ordinary March Basic (+3, consumes charge) -> sideways Move (+1) -> non-Move Basic.
    let (mut ord_a, mut u_a) = (after_tire.clone(), after_tire_undo.clone());
    apply_first(&mut ord_a, &mut u_a, 0, |a| {
        matches!(a, A::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_MARCH)
    });
    assert_eq!(ord_a.players[0].move_points, 5);
    assert!(!has_any_move_bonus(&ord_a), "March Basic must consume the 1-charge MovementCardBonus");
    apply_first(&mut ord_a, &mut u_a, 0, |a| {
        matches!(a, A::PlayCardSideways { card_id, sideways_as: SidewaysAs::Move, .. } if *card_id == card_sideways_move)
    });
    assert_eq!(ord_a.players[0].move_points, 6);
    apply_first(&mut ord_a, &mut u_a, 0, |a| {
        matches!(a, A::PlayCardBasic { card_id, .. } if *card_id == non_move_basic)
    });
    assert_eq!(ord_a.players[0].move_points, 6);

    // Order B: non-Move Basic FIRST (preserves charge!) -> March Basic (+3) -> sideways Move (+1).
    let (mut ord_b, mut u_b) = (after_tire.clone(), after_tire_undo.clone());
    apply_first(&mut ord_b, &mut u_b, 0, |a| {
        matches!(a, A::PlayCardBasic { card_id, .. } if *card_id == non_move_basic)
    });
    assert!(
        has_one_charge(&ord_b),
        "non-Move Basic play must NOT consume MovementCardBonus charge"
    );
    apply_first(&mut ord_b, &mut u_b, 0, |a| {
        matches!(a, A::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_MARCH)
    });
    assert_eq!(ord_b.players[0].move_points, 5);
    assert!(!has_any_move_bonus(&ord_b));
    apply_first(&mut ord_b, &mut u_b, 0, |a| {
        matches!(a, A::PlayCardSideways { card_id, sideways_as: SidewaysAs::Move, .. } if *card_id == card_sideways_move)
    });
    assert_eq!(ord_b.players[0].move_points, 6);

    // Order C: sideways Move FIRST (+2 = 1 + 1 bonus, consumes charge!) -> March Basic (+2) -> non-Move Basic.
    let (mut ord_c, mut u_c) = (after_tire.clone(), after_tire_undo.clone());
    apply_first(&mut ord_c, &mut u_c, 0, |a| {
        matches!(a, A::PlayCardSideways { card_id, sideways_as: SidewaysAs::Move, .. } if *card_id == card_sideways_move)
    });
    assert_eq!(ord_c.players[0].move_points, 4);
    assert!(!has_any_move_bonus(&ord_c), "sideways Move consumes the 1-charge MovementCardBonus");
    apply_first(&mut ord_c, &mut u_c, 0, |a| {
        matches!(a, A::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_MARCH)
    });
    assert_eq!(ord_c.players[0].move_points, 6);
    apply_first(&mut ord_c, &mut u_c, 0, |a| {
        matches!(a, A::PlayCardBasic { card_id, .. } if *card_id == non_move_basic)
    });
    assert_eq!(ord_c.players[0].move_points, 6);

    for (label, other) in [("Order B", &ord_b), ("Order C", &ord_c)] {
        assert_eq!(
            (
                &ord_a.players[0].hand,
                &ord_a.players[0].deck,
                &ord_a.players[0].discard,
                ord_a.players[0].move_points,
                ord_a.rng
            ),
            (
                &other.players[0].hand,
                &other.players[0].deck,
                &other.players[0].discard,
                other.players[0].move_points,
                other.rng
            ),
            "seed {seed}: {label} diverged from Order A"
        );
    }

    // Sideways Influence check (during Village BeginInteraction): walk to a Village on Turn 1,
    // EndTurn so Turn 2 starts on the Village with a full hand, play Tirelessness Basic, then
    // BeginInteraction and PlayCardSideways(Influence) — verify the MovementCardBonus charge survives!
    let mut inf_checked = false;
    for iseed in 1..400 {
        let (mut is, mut iu) = start_solo_first_recon(iseed, Hero::Wolfhawk, TACTIC_GREAT_START);
        let start = is.players[0].position.unwrap();
        let Some(path) = bfs_path(&is, start, |h| {
            h.site
                .as_ref()
                .is_some_and(|s| s.site_type == SiteType::Village && !s.is_burned)
        }) else {
            continue;
        };
        let mut reached = true;
        for step in &path {
            let mut stepped = false;
            for _ in 0..8 {
                if try_apply_move_to(&mut is, &mut iu, 0, *step) {
                    stepped = true;
                    break;
                }
                if !generate_one_more_move_card(&mut is, &mut iu, 0, None) {
                    break;
                }
            }
            if !stepped {
                reached = false;
                break;
            }
        }
        if !reached || is.combat.is_some() {
            continue;
        }
        if !enumerate_legal_actions_with_undo(&is, 0, &iu)
            .actions
            .contains(&A::EndTurn)
        {
            continue;
        }
        apply_checked(&mut is, &mut iu, 0, &A::EndTurn);
        if is.round_phase != RoundPhase::PlayerTurns {
            continue;
        }
        if matches!(is.players[0].pending.active, Some(ActivePending::PlunderDecision)) {
            apply_checked(&mut is, &mut iu, 0, &A::DeclinePlunder);
        }
        if !is.players[0]
            .hand
            .iter()
            .any(|c| c.as_str() == CARD_WOLFHAWK_TIRELESSNESS)
        {
            continue;
        }
        if !enumerate_legal_actions_with_undo(&is, 0, &iu)
            .actions
            .iter()
            .any(|a| matches!(a, A::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_WOLFHAWK_TIRELESSNESS))
        {
            continue;
        }
        apply_first(&mut is, &mut iu, 0, |a| {
            matches!(a, A::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_WOLFHAWK_TIRELESSNESS)
        });
        assert!(has_one_charge(&is));
        if !enumerate_legal_actions_with_undo(&is, 0, &iu)
            .actions
            .contains(&A::BeginInteraction)
        {
            continue;
        }
        apply_checked(&mut is, &mut iu, 0, &A::BeginInteraction);
        let menu = enumerate_legal_actions_with_undo(&is, 0, &iu).actions;
        if let Some(side_inf) = menu
            .into_iter()
            .find(|a| matches!(a, A::PlayCardSideways { sideways_as: SidewaysAs::Influence, .. }))
        {
            let inf_before = is.players[0].influence_points;
            apply_checked(&mut is, &mut iu, 0, &side_inf);
            assert_eq!(is.players[0].influence_points, inf_before + 1);
            assert!(
                has_one_charge(&is),
                "seed {iseed}: PlayCardSideways(Influence) must NOT consume MovementCardBonus charge"
            );
            inf_checked = true;
            break;
        }
    }
    assert!(inf_checked, "failed to verify sideways Influence preserving Tirelessness charge");

    // Undo after consuming charge restores exact MovementCardBonus charge and serialized state.
    let (mut undo_s, mut undo_u) = (after_tire.clone(), after_tire_undo.clone());
    let menu_before = enumerate_legal_actions_with_undo(&undo_s, 0, &undo_u).actions;
    let e = undo_s.action_epoch;
    apply_first(&mut undo_s, &mut undo_u, 0, |a| {
        matches!(a, A::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_MARCH)
    });
    assert!(!has_any_move_bonus(&undo_s));
    apply_checked_action(&mut undo_s, &mut undo_u, 0, &A::Undo, e + 1).unwrap();
    assert!(has_one_charge(&undo_s), "Undo must restore MovementCardBonus charge");
    assert_eq!(undo_s.players[0].move_points, 2);
    let mut expected = after_tire.clone();
    expected.action_epoch = e + 2;
    assert_eq!(
        serde_json::to_vec(&undo_s).unwrap(),
        serde_json::to_vec(&expected).unwrap()
    );
    assert_eq!(
        enumerate_legal_actions_with_undo(&undo_s, 0, &undo_u).actions,
        menu_before
    );
    println!("Wolfhawk seed {seed}: Tirelessness bonus verified across all 3 orders, sideways Influence, and Undo restore");
}

#[test]
fn r2_ctrl_undo_checkpoints_explore_manasearch_box_dungeon() {
    let assert_checkpointed = |s: &mut GameState, u: &mut UndoStack, label: &str| {
        assert!(!u.can_undo(), "{label}: undo.can_undo() must be false");
        let menu = enumerate_legal_actions_with_undo(s, 0, u);
        assert!(
            !menu.actions.contains(&A::Undo),
            "{label}: Undo must be absent from legal menu"
        );
        let res = apply_checked_action(s, u, 0, &A::Undo, menu.epoch);
        assert!(
            matches!(res, Err(CheckedApplyError::ActionNotLegal)),
            "{label}: direct Undo must fail with ActionNotLegal, got {res:?}"
        );
    };

    // 1. Explore checkpoint (from_setup, First Reconnaissance; up to 2 turns to reach frontier + 2 Move).
    let mut explore_verified = false;
    for seed in 1..200 {
        let (mut s, mut u) = start_solo_first_recon(seed, Hero::Tovak, TACTIC_GREAT_START);
        let frontier_centers: Vec<HexCoord> = open_frontier_tile_slots(&s)
            .into_iter()
            .filter(|slot| slot.can_place_next_tile)
            .map(|slot| slot.coord)
            .collect();
        let start = s.players[0].position.unwrap();
        let Some(path) = bfs_path(&s, start, |h| {
            h.coord.neighbors().into_iter().any(|nb| {
                !s.map.hexes.contains_key(&nb.key())
                    && frontier_centers.iter().any(|&c| nb.distance(c) <= 1)
            })
        }) else {
            continue;
        };
        let mut step_idx = 0usize;
        for _turn in 0..3 {
            if s.round_phase != RoundPhase::PlayerTurns || s.combat.is_some() {
                break;
            }
            if matches!(s.players[0].pending.active, Some(ActivePending::PlunderDecision)) {
                apply_checked(&mut s, &mut u, 0, &A::DeclinePlunder);
            }
            while step_idx < path.len() {
                let step = path[step_idx];
                let mut stepped = false;
                for _ in 0..10 {
                    if try_apply_move_to(&mut s, &mut u, 0, step) {
                        stepped = true;
                        break;
                    }
                    if !generate_one_more_move_card(&mut s, &mut u, 0, None) {
                        break;
                    }
                }
                if stepped {
                    step_idx += 1;
                } else {
                    break;
                }
            }
            if s.combat.is_some() {
                break;
            }
            if step_idx == path.len() && generate_move_points(&mut s, &mut u, 0, 2, None) {
                let menu = enumerate_legal_actions_with_undo(&s, 0, &u);
                if let Some(exp) = menu
                    .actions
                    .iter()
                    .find(|a| matches!(a, A::Explore { .. }))
                    .cloned()
                {
                    assert!(u.can_undo(), "Explore seed {seed}: undo must be available before Explore");
                    apply_checked(&mut s, &mut u, 0, &exp);
                    assert_checkpointed(&mut s, &mut u, "Explore");
                    explore_verified = true;
                    break;
                }
            }
            let menu = enumerate_legal_actions_with_undo(&s, 0, &u).actions;
            if menu.contains(&A::EndTurn) {
                apply_checked(&mut s, &mut u, 0, &A::EndTurn);
            } else {
                break;
            }
        }
        if explore_verified {
            break;
        }
    }
    assert!(explore_verified, "failed to reach Explore checkpoint from_setup");

    // 2. ManaSearch SubsetConfirm checkpoint (from_setup, First Reconnaissance Round 2 Night).
    let (mut s, mut u) = start_solo_first_recon(110, Hero::Tovak, TACTIC_GREAT_START);
    // Advance Round 1 Day -> Round 2 Night by playing 1 sideways card per turn + EndTurn.
    for _ in 0..20 {
        if s.round_phase == RoundPhase::TacticsSelection && s.time_of_day == TimeOfDay::Night {
            break;
        }
        let menu = enumerate_legal_actions_with_undo(&s, 0, &u).actions;
        if let Some(side) = menu
            .iter()
            .find(|a| matches!(a, A::PlayCardSideways { sideways_as: SidewaysAs::Move, .. }))
            .cloned()
        {
            apply_checked(&mut s, &mut u, 0, &side);
            apply_checked(&mut s, &mut u, 0, &A::EndTurn);
        } else if menu.contains(&A::EndTurn) {
            apply_checked(&mut s, &mut u, 0, &A::EndTurn);
        } else if menu.contains(&A::ForfeitTurn) {
            apply_checked(&mut s, &mut u, 0, &A::ForfeitTurn);
        } else {
            panic!("unexpected Round 1 state advancing to Night: {menu:?}");
        }
    }
    assert_eq!(s.round_phase, RoundPhase::TacticsSelection);
    assert_eq!(s.time_of_day, TimeOfDay::Night);
    apply_checked(
        &mut s,
        &mut u,
        0,
        &A::SelectTactic {
            tactic_id: TACTIC_MANA_SEARCH.into(),
        },
    );
    // Make a reversible move first so undo is non-empty before ManaSearch.
    apply_first(&mut s, &mut u, 0, |a| {
        matches!(a, A::PlayCardSideways { sideways_as: SidewaysAs::Move, .. })
    });
    assert!(u.can_undo());
    apply_checked(&mut s, &mut u, 0, &A::InitiateManaSearch);
    assert!(u.can_undo(), "InitiateManaSearch before reroll remains undoable");
    apply_checked(&mut s, &mut u, 0, &A::SubsetSelect { index: 0 });
    assert!(u.can_undo(), "SubsetSelect before reroll remains undoable");
    apply_checked(&mut s, &mut u, 0, &A::SubsetConfirm);
    assert_checkpointed(&mut s, &mut u, "ManaSearch SubsetConfirm");

    // 3. MysteriousBox reveal checkpoint (from_setup, Solo Conquest L6 HigherLevelDraft).
    let (box_seed, mut bs, mut bu) = find_solo_conquest_higher_level_seed(
        1..500,
        CARD_MYSTERIOUS_BOX,
        0,
        None,
        |h| h.iter().any(|c| c.as_str() != CARD_MYSTERIOUS_BOX && c.as_str() != CARD_WOUND),
    );
    apply_first(&mut bs, &mut bu, 0, |a| {
        matches!(
            a,
            A::PlayCardSideways { card_id, sideways_as: SidewaysAs::Move, .. }
                if card_id.as_str() != CARD_MYSTERIOUS_BOX
        )
    });
    assert!(bu.can_undo(), "box seed {box_seed}: undo must exist before Mysterious Box reveal");
    apply_first(&mut bs, &mut bu, 0, |a| {
        matches!(a, A::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_MYSTERIOUS_BOX)
    });
    assert_checkpointed(&mut bs, &mut bu, "MysteriousBox reveal");

    // 4. EnterSite Dungeon hidden enemy draw checkpoint (from_setup, Dungeon Lords 2P).
    let mut dungeon_verified = false;
    for seed in 1..400 {
        let mut ds = create_multiplayer_game(
            seed,
            &[Hero::Tovak, Hero::Arythea],
            dungeon_lords_2p(),
            SCENARIO_DUNGEON_LORDS_2P,
        );
        place_initial_tiles(&mut ds);
        let mut du = UndoStack::new();
        // Resolve any pre-game SecretSite choice if present, then select tactics with P0 going first.
        while ds.round_phase == RoundPhase::TacticsSelection {
            let Some(actor_id) = interactive_player_id(&ds).cloned() else {
                break;
            };
            let idx = ds.players.iter().position(|p| p.id == actor_id).unwrap();
            let menu = enumerate_legal_actions_with_undo(&ds, idx, &du).actions;
            if let Some(sec) = menu
                .iter()
                .find(|a| matches!(a, A::SelectSecretSiteHex { .. }))
                .cloned()
            {
                apply_checked(&mut ds, &mut du, idx, &sec);
            } else {
                let tactic = if idx == 0 {
                    TACTIC_EARLY_BIRD
                } else {
                    TACTIC_GREAT_START
                };
                apply_checked(
                    &mut ds,
                    &mut du,
                    idx,
                    &A::SelectTactic {
                        tactic_id: tactic.into(),
                    },
                );
            }
        }
        let start = ds.players[0].position.unwrap();
        let Some(path) = bfs_path(&ds, start, |h| {
            h.site
                .as_ref()
                .is_some_and(|s| s.site_type == SiteType::Dungeon && !s.is_conquered)
        }) else {
            continue;
        };
        let mut step_idx = 0usize;
        for _turn in 0..3 {
            if ds.round_phase != RoundPhase::PlayerTurns || ds.combat.is_some() {
                break;
            }
            if matches!(ds.players[0].pending.active, Some(ActivePending::PlunderDecision)) {
                apply_checked(&mut ds, &mut du, 0, &A::DeclinePlunder);
            }
            while step_idx < path.len() {
                let step = path[step_idx];
                let mut stepped = false;
                for _ in 0..10 {
                    if try_apply_move_to(&mut ds, &mut du, 0, step) {
                        stepped = true;
                        break;
                    }
                    if !generate_one_more_move_card(&mut ds, &mut du, 0, None) {
                        break;
                    }
                }
                if stepped {
                    step_idx += 1;
                } else {
                    break;
                }
            }
            if ds.combat.is_some() {
                break;
            }
            if step_idx == path.len() {
                if !du.can_undo() {
                    if let Some(side) = enumerate_legal_actions_with_undo(&ds, 0, &du)
                        .actions
                        .into_iter()
                        .find(|a| matches!(a, A::PlayCardSideways { sideways_as: SidewaysAs::Move, .. }))
                    {
                        apply_checked(&mut ds, &mut du, 0, &side);
                    }
                }
                let menu = enumerate_legal_actions_with_undo(&ds, 0, &du);
                if menu.actions.contains(&A::EnterSite) && du.can_undo() {
                    apply_checked(&mut ds, &mut du, 0, &A::EnterSite);
                    assert!(ds.combat.is_some());
                    assert_checkpointed(&mut ds, &mut du, "EnterSite Dungeon");
                    dungeon_verified = true;
                    break;
                }
            }
            // End P0 turn and pass P1 turn (1 sideways + EndTurn) to reach P0's next turn.
            if !enumerate_legal_actions_with_undo(&ds, 0, &du)
                .actions
                .contains(&A::EndTurn)
            {
                break;
            }
            apply_checked(&mut ds, &mut du, 0, &A::EndTurn);
            if ds.round_phase != RoundPhase::PlayerTurns {
                break;
            }
            if let Some(side) = enumerate_legal_actions_with_undo(&ds, 1, &du)
                .actions
                .into_iter()
                .find(|a| matches!(a, A::PlayCardSideways { sideways_as: SidewaysAs::Move, .. }))
            {
                apply_checked(&mut ds, &mut du, 1, &side);
                apply_checked(&mut ds, &mut du, 1, &A::EndTurn);
            } else {
                break;
            }
        }
        if dungeon_verified {
            break;
        }
    }
    assert!(dungeon_verified, "failed to reach Dungeon EnterSite checkpoint from_setup");
    println!("All 4 undo checkpoint boundaries (Explore, ManaSearch, MysteriousBox, Dungeon EnterSite) verified from_setup");
}

// =============================================================================
// 2. LEAD A — MysteriousBox Unused Zero-Card EndTurn (pure from_setup)
// =============================================================================

#[test]
fn r2_ctrl_fresh_turn_zero_cards_cannot_end_turn() {
    let (seed, mut s, mut u) = find_solo_conquest_higher_level_seed(
        1..500,
        CARD_MYSTERIOUS_BOX,
        0,
        None,
        |h| h.iter().any(|c| c.as_str() != CARD_MYSTERIOUS_BOX && c.as_str() != CARD_WOUND),
    );
    // Control 1: Fresh turn with 0 cards played cannot EndTurn.
    let menu = enumerate_legal_actions_with_undo(&s, 0, &u);
    assert!(
        !menu.actions.contains(&A::EndTurn),
        "seed {seed}: fresh turn with 0 cards played must not offer EndTurn"
    );
    let err = apply_checked_action(&mut s, &mut u, 0, &A::EndTurn, menu.epoch);
    assert!(matches!(err, Err(CheckedApplyError::ActionNotLegal)));

    // Control 2: Playing another non-Box card THEN MysteriousBox Unused legitimately allows EndTurn.
    let top_artifact = s.decks.artifact_deck[0].clone();
    apply_first(&mut s, &mut u, 0, |a| {
        matches!(
            a,
            A::PlayCardSideways { card_id, sideways_as: SidewaysAs::Move, .. }
                if card_id.as_str() != CARD_MYSTERIOUS_BOX
        )
    });
    apply_first(&mut s, &mut u, 0, |a| {
        matches!(a, A::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_MYSTERIOUS_BOX)
    });
    apply_checked(&mut s, &mut u, 0, &A::ResolveChoice { choice_index: 2 });
    apply_checked(&mut s, &mut u, 0, &A::EndTurn);
    assert!(s.players[0].hand.iter().any(|c| c.as_str() == CARD_MYSTERIOUS_BOX));
    assert_eq!(s.players[0].discard.len(), 1, "only the sideways card is discarded");
    assert_eq!(s.decks.artifact_deck.last(), Some(&top_artifact));
    println!("Lead A control passed on Solo Conquest L6 seed {seed}");
}

#[test]
fn r2_bug_mysterious_box_unused_allows_zero_card_end_turn() {
    let (seed, mut s, mut u) = find_solo_conquest_higher_level_seed(
        1..500,
        CARD_MYSTERIOUS_BOX,
        0,
        None,
        |h| h.iter().any(|c| c.as_str() != CARD_MYSTERIOUS_BOX && c.as_str() != CARD_WOUND),
    );
    let hand_before = s.players[0].hand.clone();
    let deck_before = s.players[0].deck.clone();

    // Play Mysterious Box as the FIRST card of the turn and choose Option 2 (Unused / skip).
    apply_first(&mut s, &mut u, 0, |a| {
        matches!(a, A::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_MYSTERIOUS_BOX)
    });
    apply_checked(&mut s, &mut u, 0, &A::ResolveChoice { choice_index: 2 });

    let menu = enumerate_legal_actions_with_undo(&s, 0, &u);
    let end_turn_offered = menu.actions.contains(&A::EndTurn);

    // Record exact EndTurn result on a clone before asserting rulebook expectation.
    let mut probe = s.clone();
    let mut probe_u = u.clone();
    let mut end_turn_detail = String::new();
    if end_turn_offered {
        apply_checked(&mut probe, &mut probe_u, 0, &A::EndTurn);
        end_turn_detail = format!(
            "EndTurn SUCCEEDED with discard={:?}, removed={:?}, hand_len={} (before {}), box_in_hand={}, deck_unchanged={}",
            probe.players[0].discard,
            probe.players[0].removed_cards,
            probe.players[0].hand.len(),
            hand_before.len(),
            probe.players[0].hand.iter().any(|c| c.as_str() == CARD_MYSTERIOUS_BOX),
            probe.players[0].deck == deck_before,
        );
    }

    assert!(
        !end_turn_offered,
        "Rulebook p.5 §5a + UE FAQ S4 (#236) violation on seed {seed}: playing Mysterious Box as the \
         first card and choosing Option 2 (Unused) kept PLAYED_CARD_FROM_HAND_THIS_TURN={} \
         (played_card_from_hand_before_play={:?}) and offered EndTurn! {end_turn_detail}",
        s.players[0].flags.contains(PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN),
        s.players[0].mysterious_box_state.as_ref().map(|b| b.played_card_from_hand_before_play),
    );
}

// =============================================================================
// 3. LEAD B — cleanup_limited_combat_turn Discards Powered & Unused Box
// =============================================================================

#[test]
fn r2_ctrl_full_turn_and_pvp_partial_destroy_powered_mysterious_box() {
    // Control 1 (ONE variable changed vs Lead B1): FaceVolkareFullTurn on the EXACT same VolkareAttack.
    let (seed, mut s, mut u) = find_volkare_attack_from_setup(CARD_MYSTERIOUS_BOX, true);
    let revealed = s.decks.artifact_deck[0].clone();
    apply_checked(
        &mut s,
        &mut u,
        0,
        &A::ResolveVolkareAttack {
            decision: VolkareAttackDecision::FaceVolkareFullTurn,
        },
    );
    apply_first(&mut s, &mut u, 0, |a| {
        matches!(a, A::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_MYSTERIOUS_BOX)
    });
    apply_checked(&mut s, &mut u, 0, &A::ResolveChoice { choice_index: 1 });
    // Finish combat (skip phases; handle any pending choice if Horn/Sword/etc.).
    for _ in 0..8 {
        if s.combat.is_none() {
            break;
        }
        let menu = enumerate_legal_actions_with_undo(&s, 0, &u).actions;
        if menu.contains(&A::EndCombatPhase) {
            apply_checked(&mut s, &mut u, 0, &A::EndCombatPhase);
        } else if let Some(c) = menu.into_iter().find(|a| matches!(a, A::ResolveChoice { .. })) {
            apply_checked(&mut s, &mut u, 0, &c);
        } else {
            break;
        }
    }
    assert!(s.combat.is_none());
    apply_checked(&mut s, &mut u, 0, &A::EndTurn);
    assert!(
        s.players[0]
            .removed_cards
            .iter()
            .any(|c| c.as_str() == CARD_MYSTERIOUS_BOX),
        "Volkare FullTurn seed {seed}: Powered Mysterious Box must move to removed_cards"
    );
    assert!(
        s.players[0]
            .discard
            .iter()
            .all(|c| c.as_str() != CARD_MYSTERIOUS_BOX),
        "Volkare FullTurn seed {seed}: Powered Mysterious Box must not land in discard"
    );
    assert_eq!(s.decks.artifact_deck.last(), Some(&revealed));

    // Control 2 (direct Powered artifact in FaceVolkareLimited): Ruby Ring Powered moves to removed_cards.
    let (ring_seed, mut rs, mut ru) = find_volkare_attack_from_setup(CARD_RUBY_RING, false);
    apply_checked(
        &mut rs,
        &mut ru,
        0,
        &A::ResolveVolkareAttack {
            decision: VolkareAttackDecision::FaceVolkareLimited,
        },
    );
    apply_first(&mut rs, &mut ru, 0, |a| {
        matches!(a, A::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_RUBY_RING)
    });
    for _ in 0..6 {
        if rs.combat.is_none() {
            break;
        }
        apply_checked(&mut rs, &mut ru, 0, &A::EndCombatPhase);
    }
    assert!(rs.combat.is_none());
    assert!(
        rs.players[0]
            .removed_cards
            .iter()
            .any(|c| c.as_str() == CARD_RUBY_RING),
        "Volkare Limited seed {ring_seed}: direct Ruby Ring Powered must be in removed_cards"
    );
    assert!(
        rs.players[0]
            .discard
            .iter()
            .all(|c| c.as_str() != CARD_RUBY_RING)
    );

    // Control 3 (PvP Partial Attendance, pvp.rs:3707): Powered Mysterious Box moves to removed_cards.
    let (pvp_seed, mut ps, mut pu) = find_pvp_mysterious_box_attendance_from_setup();
    let pvp_revealed = ps.decks.artifact_deck[0].clone();
    apply_checked(
        &mut ps,
        &mut pu,
        0,
        &A::ChoosePvpAttendance {
            attendance: PvpDefenderAttendance::Partial,
        },
    );
    // Defender (P0) acts first in PvP RangedSiege.
    apply_first(&mut ps, &mut pu, 0, |a| {
        matches!(a, A::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_MYSTERIOUS_BOX)
    });
    apply_checked(&mut ps, &mut pu, 0, &A::ResolveChoice { choice_index: 1 });
    // End any remaining choice & pass through PvP phases until PvP combat finishes.
    for _ in 0..16 {
        if ps.pvp_combat.is_none() {
            break;
        }
        let actor_id = interactive_player_id(&ps).unwrap().clone();
        let idx = ps.players.iter().position(|p| p.id == actor_id).unwrap();
        let menu = enumerate_legal_actions_with_undo(&ps, idx, &pu).actions;
        if let Some(c) = menu.iter().find(|a| matches!(a, A::ResolveChoice { .. })).cloned() {
            apply_checked(&mut ps, &mut pu, idx, &c);
        } else if menu.contains(&A::EndCombatPhase) {
            apply_checked(&mut ps, &mut pu, idx, &A::EndCombatPhase);
        } else {
            panic!("PvP Partial Powered control stuck for player {idx}: {menu:?}");
        }
    }
    assert!(ps.pvp_combat.is_none());
    assert!(
        ps.players[0]
            .removed_cards
            .iter()
            .any(|c| c.as_str() == CARD_MYSTERIOUS_BOX),
        "PvP Partial seed {pvp_seed}: Powered Mysterious Box must move to removed_cards"
    );
    assert!(
        ps.players[0]
            .discard
            .iter()
            .all(|c| c.as_str() != CARD_MYSTERIOUS_BOX)
    );
    assert_eq!(ps.decks.artifact_deck.last(), Some(&pvp_revealed));
    println!(
        "Lead B1 controls passed: Volkare FullTurn seed {seed}, direct Ruby Ring Limited seed {ring_seed}, PvP Partial seed {pvp_seed}"
    );
}

#[test]
fn r2_bug_limited_combat_powered_mysterious_box_discarded() {
    let (seed, mut s, mut u) = find_volkare_attack_from_setup(CARD_MYSTERIOUS_BOX, true);
    let revealed = s.decks.artifact_deck[0].clone();
    let fame_before = s.players[0].fame;

    apply_checked(
        &mut s,
        &mut u,
        0,
        &A::ResolveVolkareAttack {
            decision: VolkareAttackDecision::FaceVolkareLimited,
        },
    );
    apply_first(&mut s, &mut u, 0, |a| {
        matches!(a, A::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_MYSTERIOUS_BOX)
    });
    apply_checked(&mut s, &mut u, 0, &A::ResolveChoice { choice_index: 1 });
    for _ in 0..8 {
        if s.combat.is_none() {
            break;
        }
        let menu = enumerate_legal_actions_with_undo(&s, 0, &u).actions;
        if let Some(c) = menu.iter().find(|a| matches!(a, A::ResolveChoice { .. })).cloned() {
            apply_checked(&mut s, &mut u, 0, &c);
        } else if menu.contains(&A::EndCombatPhase) {
            apply_checked(&mut s, &mut u, 0, &A::EndCombatPhase);
        } else {
            break;
        }
    }
    assert!(s.combat.is_none());
    assert_eq!(
        s.decks.artifact_deck.last(),
        Some(&revealed),
        "revealed artifact returned to bottom of artifact_deck"
    );
    assert!(
        s.players[0].fame >= fame_before + 1,
        "Mysterious Box Powered granted +1 Fame"
    );

    assert!(
        s.players[0]
            .removed_cards
            .iter()
            .any(|c| c.as_str() == CARD_MYSTERIOUS_BOX)
            && s.players[0]
                .discard
                .iter()
                .all(|c| c.as_str() != CARD_MYSTERIOUS_BOX),
        "Rulebook p.4 (line 202) + artifacts.md:71 violation on Volkare's Return L6 seed {seed}: \
         Powered Mysterious Box (revealed={}) during FaceVolkareLimited was moved to discard={:?} \
         instead of removed_cards={:?} by cleanup_limited_combat_turn!",
        revealed.as_str(),
        s.players[0].discard,
        s.players[0].removed_cards,
    );
}

#[test]
fn r2_ctrl_full_turn_and_pvp_partial_return_unused_mysterious_box() {
    // Control 1 (ONE variable changed vs Lead B2): FaceVolkareFullTurn on the EXACT same VolkareAttack.
    let (seed, mut s, mut u) = find_volkare_attack_from_setup(CARD_MYSTERIOUS_BOX, true);
    let revealed = s.decks.artifact_deck[0].clone();
    apply_checked(
        &mut s,
        &mut u,
        0,
        &A::ResolveVolkareAttack {
            decision: VolkareAttackDecision::FaceVolkareFullTurn,
        },
    );
    apply_first(&mut s, &mut u, 0, |a| {
        matches!(a, A::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_MYSTERIOUS_BOX)
    });
    apply_checked(&mut s, &mut u, 0, &A::ResolveChoice { choice_index: 2 });
    // Also play a second non-Box card so EndTurn does not depend on Lead A.
    let menu = enumerate_legal_actions_with_undo(&s, 0, &u).actions;
    if let Some(side) = menu
        .into_iter()
        .find(|a| matches!(a, A::PlayCardSideways { card_id, .. } if card_id.as_str() != CARD_MYSTERIOUS_BOX))
    {
        apply_checked(&mut s, &mut u, 0, &side);
    }
    for _ in 0..6 {
        if s.combat.is_none() {
            break;
        }
        apply_checked(&mut s, &mut u, 0, &A::EndCombatPhase);
    }
    assert!(s.combat.is_none());
    // EndTurn is legally earned via HAS_COMBATTED_THIS_TURN (independent of Lead A).
    apply_checked(&mut s, &mut u, 0, &A::EndTurn);
    assert!(
        s.players[0]
            .hand
            .iter()
            .any(|c| c.as_str() == CARD_MYSTERIOUS_BOX),
        "Volkare FullTurn seed {seed}: Unused Mysterious Box must return to hand"
    );
    assert!(
        s.players[0]
            .discard
            .iter()
            .all(|c| c.as_str() != CARD_MYSTERIOUS_BOX)
    );
    assert_eq!(s.decks.artifact_deck.last(), Some(&revealed));

    // Control 2 (PvP Partial Attendance, pvp.rs:3707): Unused Mysterious Box returns to hand.
    let (pvp_seed, mut ps, mut pu) = find_pvp_mysterious_box_attendance_from_setup();
    let pvp_revealed = ps.decks.artifact_deck[0].clone();
    apply_checked(
        &mut ps,
        &mut pu,
        0,
        &A::ChoosePvpAttendance {
            attendance: PvpDefenderAttendance::Partial,
        },
    );
    apply_first(&mut ps, &mut pu, 0, |a| {
        matches!(a, A::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_MYSTERIOUS_BOX)
    });
    apply_checked(&mut ps, &mut pu, 0, &A::ResolveChoice { choice_index: 2 });
    for _ in 0..12 {
        if ps.pvp_combat.is_none() {
            break;
        }
        let actor_id = interactive_player_id(&ps).unwrap().clone();
        let idx = ps.players.iter().position(|p| p.id == actor_id).unwrap();
        apply_checked(&mut ps, &mut pu, idx, &A::EndCombatPhase);
    }
    assert!(ps.pvp_combat.is_none());
    assert!(
        ps.players[0]
            .hand
            .iter()
            .any(|c| c.as_str() == CARD_MYSTERIOUS_BOX),
        "PvP Partial seed {pvp_seed}: Unused Mysterious Box must return to hand"
    );
    assert!(
        ps.players[0]
            .discard
            .iter()
            .all(|c| c.as_str() != CARD_MYSTERIOUS_BOX)
    );
    assert_eq!(ps.decks.artifact_deck.last(), Some(&pvp_revealed));
    println!(
        "Lead B2 controls passed: Volkare FullTurn seed {seed}, PvP Partial seed {pvp_seed}"
    );
}

#[test]
fn r2_bug_limited_combat_unused_mysterious_box_discarded() {
    let (seed, mut s, mut u) = find_volkare_attack_from_setup(CARD_MYSTERIOUS_BOX, true);
    let revealed = s.decks.artifact_deck[0].clone();

    apply_checked(
        &mut s,
        &mut u,
        0,
        &A::ResolveVolkareAttack {
            decision: VolkareAttackDecision::FaceVolkareLimited,
        },
    );
    apply_first(&mut s, &mut u, 0, |a| {
        matches!(a, A::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_MYSTERIOUS_BOX)
    });
    apply_checked(&mut s, &mut u, 0, &A::ResolveChoice { choice_index: 2 });
    for _ in 0..6 {
        if s.combat.is_none() {
            break;
        }
        apply_checked(&mut s, &mut u, 0, &A::EndCombatPhase);
    }
    assert!(s.combat.is_none());
    assert_eq!(s.decks.artifact_deck.last(), Some(&revealed));

    assert!(
        s.players[0]
            .hand
            .iter()
            .any(|c| c.as_str() == CARD_MYSTERIOUS_BOX)
            && s.players[0]
                .discard
                .iter()
                .all(|c| c.as_str() != CARD_MYSTERIOUS_BOX),
        "artifacts.md:71 violation on Volkare's Return L6 seed {seed}: Unused Mysterious Box \
         (Option 2) during FaceVolkareLimited was moved to discard={:?} instead of returning to \
         hand={:?} by cleanup_limited_combat_turn!",
        s.players[0].discard,
        s.players[0].hand,
    );
}

// =============================================================================
// 4. LEAD C — MysteriousBox Revealing Unit-Assigned Banner (pure from_setup)
// =============================================================================

#[test]
fn r2_ctrl_direct_banner_of_glory_zero_units_disallowed() {
    let (seed, mut s, mut u) = find_solo_conquest_higher_level_seed(
        1..500,
        CARD_BANNER_OF_GLORY,
        0,
        None,
        |_| true,
    );
    assert!(s.players[0].units.is_empty());
    let hand_idx = s.players[0]
        .hand
        .iter()
        .position(|c| c.as_str() == CARD_BANNER_OF_GLORY)
        .unwrap();
    let menu = enumerate_legal_actions_with_undo(&s, 0, &u);
    assert!(
        !menu.actions.iter().any(|a| matches!(
            a,
            A::PlayCardBasic { card_id, .. } | A::AssignBanner { card_id, .. }
                if card_id.as_str() == CARD_BANNER_OF_GLORY
        )),
        "seed {seed}: direct Banner of Glory with 0 units must have neither PlayCardBasic nor AssignBanner"
    );
    let err = apply_checked_action(
        &mut s,
        &mut u,
        0,
        &A::PlayCardBasic {
            hand_index: hand_idx,
            card_id: CARD_BANNER_OF_GLORY.into(),
        },
        menu.epoch,
    );
    assert!(matches!(err, Err(CheckedApplyError::ActionNotLegal)));
    println!("Lead C1 control passed on Solo Conquest L6 seed {seed}");
}

#[test]
fn r2_bug_mysterious_box_banner_basic_zero_units_grants_fame() {
    let (seed, mut s, mut u) = find_solo_conquest_higher_level_seed(
        1..5000,
        CARD_MYSTERIOUS_BOX,
        0,
        Some(CARD_BANNER_OF_GLORY),
        |_| true,
    );
    assert!(s.players[0].units.is_empty());
    let fame_before = s.players[0].fame;

    apply_first(&mut s, &mut u, 0, |a| {
        matches!(a, A::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_MYSTERIOUS_BOX)
    });
    assert_eq!(
        s.players[0]
            .mysterious_box_state
            .as_ref()
            .map(|b| b.revealed_artifact_id.as_str()),
        Some(CARD_BANNER_OF_GLORY)
    );

    let menu = enumerate_legal_actions_with_undo(&s, 0, &u);
    let opt0_offered = menu.actions.contains(&A::ResolveChoice { choice_index: 0 });
    let mut detail = String::new();
    if opt0_offered {
        let mut probe = s.clone();
        let mut pu = u.clone();
        apply_checked(&mut probe, &mut pu, 0, &A::ResolveChoice { choice_index: 0 });
        detail = format!(
            "Executing Option 0 SUCCEEDED: fame {} -> {}, units={}, attached_banners={:?}, used_as={:?}",
            fame_before,
            probe.players[0].fame,
            probe.players[0].units.len(),
            probe.players[0].attached_banners,
            probe.players[0].mysterious_box_state.as_ref().map(|b| b.used_as),
        );
    }

    assert!(
        !opt0_offered,
        "artifacts.md:18,71 + #1789 violation on Solo Conquest L6 seed {seed}: Mysterious Box \
         revealed Banner of Glory while player controlled 0 units, yet Option 0 (Noop basic + \
         GainFame(1)) was offered! {detail}"
    );
}

#[test]
fn r2_ctrl_direct_banner_of_glory_with_unit_attaches() {
    let (seed, mut s, mut u) = find_solo_conquest_higher_level_seed(
        1..500,
        CARD_BANNER_OF_GLORY,
        1,
        None,
        |_| true,
    );
    assert_eq!(s.players[0].units.len(), 1);
    let unit_iid = s.players[0].units[0].instance_id.clone();

    apply_first(&mut s, &mut u, 0, |a| {
        matches!(
            a,
            A::AssignBanner { card_id, unit_instance_id, .. }
                if card_id.as_str() == CARD_BANNER_OF_GLORY && *unit_instance_id == unit_iid
        )
    });
    assert!(
        s.players[0].attached_banners.iter().any(|b| {
            b.banner_id.as_str() == CARD_BANNER_OF_GLORY && b.unit_instance_id == unit_iid
        }),
        "seed {seed}: direct AssignBanner must attach Banner of Glory to the controlled unit"
    );
    println!("Lead C2 control passed on Solo Conquest L6 seed {seed}");
}

#[test]
fn r2_bug_mysterious_box_banner_basic_with_unit_fails_to_attach() {
    let (seed, mut s, mut u) = find_solo_conquest_higher_level_seed(
        1..5000,
        CARD_MYSTERIOUS_BOX,
        1,
        Some(CARD_BANNER_OF_GLORY),
        |_| true,
    );
    assert_eq!(s.players[0].units.len(), 1);
    let fame_before = s.players[0].fame;

    apply_first(&mut s, &mut u, 0, |a| {
        matches!(a, A::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_MYSTERIOUS_BOX)
    });
    apply_checked(&mut s, &mut u, 0, &A::ResolveChoice { choice_index: 0 });

    let attached = s.players[0]
        .attached_banners
        .iter()
        .any(|b| b.banner_id.as_str() == CARD_MYSTERIOUS_BOX);
    let used_as = s.players[0].mysterious_box_state.as_ref().map(|b| b.used_as);
    assert!(
        attached || s.players[0].pending.has_active(),
        "artifacts.md:18,71 + #236 violation on Solo Conquest L6 seed {seed}: Mysterious Box \
         revealed Banner of Glory with 1 ready unit, Option 0 completed immediately with \
         fame {} -> {}, used_as={used_as:?}, attached_banners={:?} (never attached as Banner!)",
        fame_before,
        s.players[0].fame,
        s.players[0].attached_banners,
    );
    assert_eq!(used_as, Some(MysteriousBoxUsage::Banner));
}

// =============================================================================
// 5. LEAD 3 — PvP StealPvpArtifact on Banner of Command (pure from_setup)
// =============================================================================

/// Pure `from_setup` 2-player Full Conquest L4 (`higher_level_influence_per_level = 20`)
/// legal trace reaching PvP Melee `AssignDamage` where:
/// - Player 0 (Blocker, Level 4 -> `command_tokens == 2`) controls 3 units:
///   2 normal units filling both Level-4 Command slots + Unit 3 recruited via `CARD_BANNER_OF_COMMAND` (attached!),
/// - Player 1 (Aggressor) has enough PvP Melee `remaining_damage` (`>= unit_3_armor + 5`)
///   to wound Unit 3 and steal `CARD_BANNER_OF_COMMAND`.
fn find_pvp_banner_of_command_steal_from_setup() -> (u32, GameState, UndoStack, mk_types::ids::UnitInstanceId) {
    let mut bdiag = [0u32; 14];
    for seed in 1..2000 {
        let mut cfg = full_conquest_2p();
        apply_higher_level_variant(&mut cfg, 4, Some(20)).unwrap();
        let mut state = create_multiplayer_game(
            seed,
            &[Hero::Tovak, Hero::Arythea],
            cfg,
            SCENARIO_FULL_CONQUEST_2P,
        );
        place_initial_tiles(&mut state);
        let mut undo = UndoStack::new();

        // P0 drafts Banner of Command (12 Inf) + 2 Units (filling BOTH Level-4 Command slots: 2/2).
        if !finish_pregame_higher_level_for_player(
            &mut state,
            &mut undo,
            0,
            Some(CARD_BANNER_OF_COMMAND),
            2,
        ) {
            bdiag[0] += 1;
            continue;
        }
        // P1 drafts 2 Units to bring ample Melee Attack power.
        if !finish_pregame_higher_level_for_player(&mut state, &mut undo, 1, None, 2) {
            bdiag[1] += 1;
            continue;
        }

        // Tactics: P0 Early Bird (1), P1 Great Start (2).
        select_2p_tactics_p0_first(&mut state, &mut undo);

        // Find a revealed Village hex reachable by P0.
        let p0_start = state.players[0].position.unwrap();
        let Some(path) = bfs_path(&state, p0_start, |h| {
            h.site
                .as_ref()
                .is_some_and(|s| s.site_type == SiteType::Village && !s.is_burned)
        }) else {
            bdiag[2] += 1;
            continue;
        };
        let village_hex = *path.last().unwrap();

        let mut p0_idx = 0usize;
        while p0_idx < path.len() {
            let mut stepped = false;
            for _ in 0..8 {
                if try_apply_move_to(&mut state, &mut undo, 0, path[p0_idx]) {
                    stepped = true;
                    break;
                }
                if !generate_one_more_move_card(
                    &mut state,
                    &mut undo,
                    0,
                    Some(CARD_BANNER_OF_COMMAND),
                ) {
                    break;
                }
            }
            if stepped {
                p0_idx += 1;
            } else {
                break;
            }
        }
        if state.combat.is_some()
            || !enumerate_legal_actions_with_undo(&state, 0, &undo)
                .actions
                .contains(&A::EndTurn)
        {
            bdiag[3] += 1;
            continue;
        }
        apply_checked(&mut state, &mut undo, 0, &A::EndTurn);

        let p1_stop_len = path.len().saturating_sub(1);
        let mut p1_idx = 0usize;
        while p1_idx < p1_stop_len {
            let target = path[p1_idx];
            if state.players[0].position == Some(target) {
                break;
            }
            let mut stepped = false;
            for _ in 0..8 {
                if try_apply_move_to(&mut state, &mut undo, 1, target) {
                    stepped = true;
                    break;
                }
                if !generate_one_more_move_card(&mut state, &mut undo, 1, None) {
                    break;
                }
            }
            if stepped {
                p1_idx += 1;
            } else {
                break;
            }
        }
        if state.combat.is_some() || state.pvp_combat.is_some() {
            bdiag[4] += 1;
            continue;
        }
        if !enumerate_legal_actions_with_undo(&state, 1, &undo)
            .actions
            .contains(&A::EndTurn)
        {
            if let Some(side) = enumerate_legal_actions_with_undo(&state, 1, &undo)
                .actions
                .into_iter()
                .find(|a| matches!(a, A::PlayCardSideways { sideways_as: SidewaysAs::Move, .. }))
            {
                apply_checked(&mut state, &mut undo, 1, &side);
            } else {
                bdiag[5] += 1;
                continue;
            }
        }
        apply_checked(&mut state, &mut undo, 1, &A::EndTurn);
        if state.round_phase != RoundPhase::PlayerTurns {
            bdiag[6] += 1;
            continue;
        }

        if matches!(
            state.players[0].pending.active,
            Some(ActivePending::PlunderDecision)
        ) {
            apply_checked(&mut state, &mut undo, 0, &A::DeclinePlunder);
        }
        if !state.players[0]
            .hand
            .iter()
            .any(|c| c.as_str() == CARD_BANNER_OF_COMMAND)
        {
            bdiag[7] += 1;
            continue;
        }
        while p0_idx < path.len() {
            let mut stepped = false;
            for _ in 0..8 {
                if try_apply_move_to(&mut state, &mut undo, 0, path[p0_idx]) {
                    stepped = true;
                    break;
                }
                if !generate_one_more_move_card(
                    &mut state,
                    &mut undo,
                    0,
                    Some(CARD_BANNER_OF_COMMAND),
                ) {
                    break;
                }
            }
            if stepped {
                p0_idx += 1;
            } else {
                break;
            }
        }
        if state.players[0].position != Some(village_hex) || state.combat.is_some() {
            bdiag[8] += 1;
            continue;
        }
        let menu = enumerate_legal_actions_with_undo(&state, 0, &undo);
        if !menu.actions.contains(&A::BeginInteraction) {
            bdiag[9] += 1;
            continue;
        }
        apply_checked(&mut state, &mut undo, 0, &A::BeginInteraction);
        let menu = enumerate_legal_actions_with_undo(&state, 0, &undo);
        let Some(play_boc) = menu.actions.into_iter().find(|a| {
            matches!(a, A::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_BANNER_OF_COMMAND)
        }) else {
            bdiag[10] += 1;
            continue;
        };
        apply_checked(&mut state, &mut undo, 0, &play_boc);
        for _ in 0..5 {
            let menu = enumerate_legal_actions_with_undo(&state, 0, &undo).actions;
            if menu.iter().any(|a| matches!(a, A::RecruitUnit { .. })) {
                break;
            }
            if let Some(inf) = menu.into_iter().find(|a| {
                matches!(a, A::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_PROMISE)
                    || matches!(a, A::PlayCardSideways { sideways_as: SidewaysAs::Influence, .. })
            }) {
                apply_checked(&mut state, &mut undo, 0, &inf);
            } else {
                break;
            }
        }
        let menu = enumerate_legal_actions_with_undo(&state, 0, &undo).actions;
        let recruit = menu
            .into_iter()
            .filter_map(|a| match &a {
                A::RecruitUnit { unit_id, .. } => {
                    let armor = get_unit(unit_id.as_str()).map(|d| d.armor).unwrap_or(99);
                    Some((armor, a))
                }
                _ => None,
            })
            .min_by_key(|(armor, _)| *armor)
            .map(|(_, a)| a);
        let Some(recruit_action) = recruit else {
            bdiag[11] += 1;
            continue;
        };
        apply_checked(&mut state, &mut undo, 0, &recruit_action);
        let Some(boc_unit_iid) = state.players[0]
            .attached_banners
            .iter()
            .find(|b| b.banner_id.as_str() == CARD_BANNER_OF_COMMAND)
            .map(|b| b.unit_instance_id.clone())
        else {
            bdiag[12] += 1;
            continue;
        };
        assert_eq!(state.players[0].units.len(), 3);
        assert_eq!(effective_command_slots(&state.players[0]), 3);
        apply_checked(&mut state, &mut undo, 0, &A::EndTurn);

        if matches!(
            state.players[1].pending.active,
            Some(ActivePending::PlunderDecision)
        ) {
            apply_checked(&mut state, &mut undo, 1, &A::DeclinePlunder);
        }
        let mut p1_reached = true;
        while p1_idx < path.len() {
            let mut stepped = false;
            for _ in 0..8 {
                if try_apply_move_to(&mut state, &mut undo, 1, path[p1_idx]) {
                    stepped = true;
                    break;
                }
                if !generate_one_more_move_card(&mut state, &mut undo, 1, Some(CARD_RAGE)) {
                    break;
                }
            }
            if stepped {
                p1_idx += 1;
            } else {
                p1_reached = false;
                break;
            }
        }
        if !p1_reached {
            bdiag[13] += 1;
            continue;
        }
        if state.pvp_combat.is_none() {
            let menu = enumerate_legal_actions_with_undo(&state, 1, &undo);
            if let Some(init) = menu
                .actions
                .into_iter()
                .find(|a| matches!(a, A::InitiatePvp { .. }))
            {
                apply_checked(&mut state, &mut undo, 1, &init);
            } else {
                continue;
            }
        }

        // P0 attends Partial (declining Village plunder pre-attendance if offered); both pass RangedSiege -> Melee!
        if enumerate_legal_actions_with_undo(&state, 0, &undo)
            .actions
            .contains(&A::DeclinePlunder)
        {
            apply_checked(&mut state, &mut undo, 0, &A::DeclinePlunder);
        }
        if !enumerate_legal_actions_with_undo(&state, 0, &undo)
            .actions
            .contains(&A::ChoosePvpAttendance {
                attendance: PvpDefenderAttendance::Partial,
            })
        {
            continue;
        }
        apply_checked(
            &mut state,
            &mut undo,
            0,
            &A::ChoosePvpAttendance {
                attendance: PvpDefenderAttendance::Partial,
            },
        );
        // RangedSiege: P0 passes, P1 passes -> Melee.
        apply_checked(&mut state, &mut undo, 0, &A::EndCombatPhase);
        apply_checked(&mut state, &mut undo, 1, &A::EndCombatPhase);
        if state.pvp_combat.as_ref().map(|p| p.phase) != Some(PvpCombatPhase::Melee) {
            continue;
        }

        // P1 piles on Melee Attack (units, powered Rage/Determination/Swiftness/AAs, basic Rage, sideways Attack).
        for _ in 0..16 {
            let menu = enumerate_legal_actions_with_undo(&state, 1, &undo).actions;
            let next_atk = menu
                .iter()
                .find(|a| matches!(a, A::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_RAGE))
                .or_else(|| {
                    menu.iter().find(|a| {
                        matches!(a, A::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_RAGE)
                    })
                })
                .or_else(|| {
                    menu.iter().find(|a| {
                        matches!(a, A::PlayCardPowered { .. } | A::PlayCardBasic { .. } | A::ActivateUnit { .. })
                    })
                })
                .or_else(|| {
                    menu.iter()
                        .find(|a| matches!(a, A::PlayCardSideways { sideways_as: SidewaysAs::Attack, .. }))
                })
                .cloned();
            let Some(act) = next_atk else {
                break;
            };
            apply_checked(&mut state, &mut undo, 1, &act);
            // Resolve any simple choice (e.g. ManaSourceSelect / Battle Versatility Attack).
            while state.players[1].pending.has_active() {
                let cmenu = enumerate_legal_actions_with_undo(&state, 1, &undo).actions;
                if let Some(c) = cmenu.into_iter().find(|a| matches!(a, A::ResolveChoice { .. })) {
                    apply_checked(&mut state, &mut undo, 1, &c);
                } else {
                    break;
                }
            }
            if state.players[1].pending.has_active() {
                break;
            }
        }
        if state.players[1].pending.has_active() {
            continue;
        }
        let menu = enumerate_legal_actions_with_undo(&state, 1, &undo).actions;
        if !menu.contains(&A::ResolveAttack) {
            continue;
        }
        apply_checked(&mut state, &mut undo, 1, &A::ResolveAttack);
        // P0 passes Block -> P1 enters Melee AssignDamage!
        apply_checked(&mut state, &mut undo, 0, &A::EndCombatPhase);
        let Some(pvp) = state.pvp_combat.as_ref() else {
            continue;
        };
        if pvp.sub_phase != PvpSubPhase::AssignDamage {
            continue;
        }
        let rem = pvp.pending_attack.as_ref().map(|a| a.remaining_damage).unwrap_or(0);
        let unit2_armor = state.players[0]
            .units
            .iter()
            .find(|u| u.instance_id == boc_unit_iid)
            .and_then(|u| get_unit(u.unit_id.as_str()))
            .map(|d| d.armor)
            .unwrap_or(99);
        if rem < unit2_armor + 5 {
            continue;
        }
        // Verify P1 can legally wound Unit 2 and then steal Banner of Command!
        let mut probe = state.clone();
        let mut pu = undo.clone();
        let wound_action = A::AssignPvpDamageToUnit {
            unit_instance_id: boc_unit_iid.clone(),
        };
        let menu = enumerate_legal_actions_with_undo(&probe, 1, &pu);
        if !menu.actions.contains(&wound_action) {
            continue;
        }
        apply_checked(&mut probe, &mut pu, 1, &wound_action);
        let steal_action = A::StealPvpArtifact {
            card_id: CARD_BANNER_OF_COMMAND.into(),
            location: PvpArtifactLocation::WoundedUnit,
            unit_instance_id: Some(boc_unit_iid.clone()),
        };
        if enumerate_legal_actions_with_undo(&probe, 1, &pu)
            .actions
            .contains(&steal_action)
        {
            return (seed, state, undo, boc_unit_iid);
        }
    }
    panic!("no Full Conquest 2P L4 seed reached PvP Banner of Command wound+steal from_setup; bdiag={bdiag:?}");
}

#[test]
fn r2_ctrl_pvp_steal_normal_banner_preserves_command_limit() {
    // Control 1: Pure from_setup 2P Full Conquest L2 where P0 attaches Banner of Courage to
    // Unit 1 (1/1 normal slot) and P1 wounds Unit 1 and steals Banner of Courage -> P0 stays at
    // 1 unit <= 1 command slot.
    let mut found = false;
    for seed in 1..4000 {
        let mut cfg = full_conquest_2p();
        apply_higher_level_variant(&mut cfg, 2, Some(20)).unwrap();
        let mut state = create_multiplayer_game(
            seed,
            &[Hero::Tovak, Hero::Arythea],
            cfg,
            SCENARIO_FULL_CONQUEST_2P,
        );
        place_initial_tiles(&mut state);
        let mut undo = UndoStack::new();
        if !finish_pregame_higher_level_for_player(
            &mut state,
            &mut undo,
            0,
            Some(CARD_BANNER_OF_COURAGE),
            1,
        ) {
            continue;
        }
        if !state.players[0]
            .hand
            .iter()
            .any(|c| c.as_str() == CARD_BANNER_OF_COURAGE)
        {
            continue;
        }
        if !finish_pregame_higher_level_for_player(&mut state, &mut undo, 1, None, 1) {
            continue;
        }
        select_2p_tactics_p0_first(&mut state, &mut undo);
        let unit_iid = state.players[0].units[0].instance_id.clone();
        apply_first(&mut state, &mut undo, 0, |a| {
            matches!(
                a,
                A::AssignBanner { card_id, unit_instance_id, .. }
                    if card_id.as_str() == CARD_BANNER_OF_COURAGE && *unit_instance_id == unit_iid
            )
        });
        let p0_start = state.players[0].position.unwrap();
        let Some(target_hex) = p0_start.neighbors().into_iter().find(|nb| {
            state.map.hexes.get(&nb.key()).is_some_and(|h| {
                !matches!(h.terrain, Terrain::Mountain | Terrain::Lake | Terrain::Ocean)
                    && h.rampaging_enemies.is_empty()
                    && h.site.as_ref().is_none_or(|s| {
                        !matches!(
                            s.site_type,
                            SiteType::Portal | SiteType::Keep | SiteType::MageTower | SiteType::City
                        )
                    })
            })
        }) else {
            continue;
        };
        let mut p0_moved = false;
        for _ in 0..5 {
            if try_apply_move_to(&mut state, &mut undo, 0, target_hex) {
                p0_moved = true;
                break;
            }
            if !generate_one_more_move_card(&mut state, &mut undo, 0, None) {
                break;
            }
        }
        if !p0_moved || state.combat.is_some() {
            continue;
        }
        apply_checked(&mut state, &mut undo, 0, &A::EndTurn);

        // P1 moves onto target_hex -> initiates PvP.
        let mut p1_moved = false;
        for _ in 0..5 {
            if try_apply_move_to(&mut state, &mut undo, 1, target_hex) {
                p1_moved = true;
                break;
            }
            if !generate_one_more_move_card(&mut state, &mut undo, 1, Some(CARD_RAGE)) {
                break;
            }
        }
        if !p1_moved {
            continue;
        }
        if state.pvp_combat.is_none() {
            let menu = enumerate_legal_actions_with_undo(&state, 1, &undo);
            if let Some(init) = menu.actions.into_iter().find(|a| matches!(a, A::InitiatePvp { .. })) {
                apply_checked(&mut state, &mut undo, 1, &init);
            } else {
                continue;
            }
        }
        apply_checked(
            &mut state,
            &mut undo,
            0,
            &A::ChoosePvpAttendance {
                attendance: PvpDefenderAttendance::Partial,
            },
        );
        apply_checked(&mut state, &mut undo, 0, &A::EndCombatPhase);
        apply_checked(&mut state, &mut undo, 1, &A::EndCombatPhase);
        if state.pvp_combat.as_ref().map(|p| p.phase) != Some(PvpCombatPhase::Melee) {
            continue;
        }
        for _ in 0..16 {
            let menu = enumerate_legal_actions_with_undo(&state, 1, &undo).actions;
            let next_atk = menu
                .iter()
                .find(|a| matches!(a, A::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_RAGE))
                .or_else(|| {
                    menu.iter().find(|a| {
                        matches!(a, A::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_RAGE)
                    })
                })
                .or_else(|| {
                    menu.iter().find(|a| {
                        matches!(a, A::PlayCardPowered { .. } | A::PlayCardBasic { .. } | A::ActivateUnit { .. })
                    })
                })
                .or_else(|| {
                    menu.iter()
                        .find(|a| matches!(a, A::PlayCardSideways { sideways_as: SidewaysAs::Attack, .. }))
                })
                .cloned();
            let Some(act) = next_atk else {
                break;
            };
            apply_checked(&mut state, &mut undo, 1, &act);
            while state.players[1].pending.has_active() {
                let cmenu = enumerate_legal_actions_with_undo(&state, 1, &undo).actions;
                if let Some(c) = cmenu.into_iter().find(|a| matches!(a, A::ResolveChoice { .. })) {
                    apply_checked(&mut state, &mut undo, 1, &c);
                } else {
                    break;
                }
            }
            if state.players[1].pending.has_active() {
                break;
            }
        }
        if state.players[1].pending.has_active() {
            continue;
        }
        if !enumerate_legal_actions_with_undo(&state, 1, &undo)
            .actions
            .contains(&A::ResolveAttack)
        {
            continue;
        }
        apply_checked(&mut state, &mut undo, 1, &A::ResolveAttack);
        apply_checked(&mut state, &mut undo, 0, &A::EndCombatPhase);
        let wound = A::AssignPvpDamageToUnit {
            unit_instance_id: unit_iid.clone(),
        };
        if !enumerate_legal_actions_with_undo(&state, 1, &undo)
            .actions
            .contains(&wound)
        {
            continue;
        }
        apply_checked(&mut state, &mut undo, 1, &wound);
        let steal = A::StealPvpArtifact {
            card_id: CARD_BANNER_OF_COURAGE.into(),
            location: PvpArtifactLocation::WoundedUnit,
            unit_instance_id: Some(unit_iid.clone()),
        };
        if !enumerate_legal_actions_with_undo(&state, 1, &undo)
            .actions
            .contains(&steal)
        {
            continue;
        }
        apply_checked(&mut state, &mut undo, 1, &steal);
        assert!(state.players[1]
            .discard
            .iter()
            .any(|c| c.as_str() == CARD_BANNER_OF_COURAGE));
        assert_eq!(state.players[0].units.len(), 1);
        assert_eq!(effective_command_slots(&state.players[0]), 1);
        assert!(state.players[0].units.len() <= effective_command_slots(&state.players[0]));
        println!("Lead 3 control passed on Full Conquest 2P L2 seed {seed}");
        found = true;
        break;
    }
    assert!(found, "failed to find PvP normal banner steal control seed");
}

#[test]
fn r2_bug_pvp_steal_banner_of_command_leaves_blocker_over_command_limit() {
    let (seed, mut s, mut u, boc_unit_iid) = find_pvp_banner_of_command_steal_from_setup();

    assert_eq!(s.players[0].level, 4);
    assert_eq!(s.players[0].command_tokens, 2);
    assert_eq!(s.players[0].units.len(), 3);
    assert_eq!(effective_command_slots(&s.players[0]), 3);

    // P1 wounds Unit 2 (the Banner of Command unit) and steals Banner of Command.
    apply_checked(
        &mut s,
        &mut u,
        1,
        &A::AssignPvpDamageToUnit {
            unit_instance_id: boc_unit_iid.clone(),
        },
    );
    apply_checked(
        &mut s,
        &mut u,
        1,
        &A::StealPvpArtifact {
            card_id: CARD_BANNER_OF_COMMAND.into(),
            location: PvpArtifactLocation::WoundedUnit,
            unit_instance_id: Some(boc_unit_iid.clone()),
        },
    );

    assert!(s.players[1]
        .discard
        .iter()
        .any(|c| c.as_str() == CARD_BANNER_OF_COMMAND));
    assert!(s.players[0]
        .attached_banners
        .iter()
        .all(|b| b.banner_id.as_str() != CARD_BANNER_OF_COMMAND));

    let units_after = s.players[0].units.len();
    let slots_after = effective_command_slots(&s.players[0]);
    let boc_unit_still_present = s.players[0]
        .units
        .iter()
        .any(|u| u.instance_id == boc_unit_iid);

    assert!(
        units_after <= slots_after && !boc_unit_still_present,
        "Rulebook line 223 + Lost Legion Banner of Command rule violation on Full Conquest 2P L4 \
         seed {seed}: after P1 stole Banner of Command from wounded unit {}, Blocker still holds \
         {units_after} units with only {slots_after} effective Command slot(s) \
         (command_tokens={}, boc_unit_still_present={boc_unit_still_present})!",
        boc_unit_iid.as_str(),
        s.players[0].command_tokens,
    );
}
