use mk_data::cards::{
    CARD_BANNER_OF_COMMAND, CARD_BANNER_OF_GLORY, CARD_MARCH, CARD_MYSTERIOUS_BOX, CARD_RAGE,
    CARD_RUBY_RING, CARD_SWIFTNESS, CARD_WOUND,
};
use mk_data::levels::get_level_stats;
use mk_data::scenarios::{
    full_conquest_2p, volkares_return_2p, SCENARIO_FULL_CONQUEST_2P, SCENARIO_VOLKARES_RETURN_2P,
};
use mk_data::skills::{
    SKILL_ARYTHEA_DARK_FIRE_MAGIC, SKILL_ARYTHEA_MOTIVATION, SKILL_GOLDYX_SOURCE_OPENING,
    SKILL_NOROWAS_PRAYER_OF_WEATHER, SKILL_TOVAK_MOTIVATION,
};
use mk_data::tactics::{
    TACTIC_EARLY_BIRD, TACTIC_FROM_THE_DUSK, TACTIC_GREAT_START, TACTIC_MIDNIGHT_MEDITATION,
    TACTIC_SPARING_POWER, TACTIC_THE_RIGHT_MOMENT,
};
use mk_data::units::{UNIT_FORESTERS, UNIT_PEASANTS};
use mk_engine::action_pipeline::apply_checked_action;
use mk_engine::legal_actions::{enumerate_legal_actions_with_undo, interactive_player_id};
use mk_engine::setup::{create_multiplayer_game, place_initial_tiles};
use mk_engine::undo::UndoStack;
use mk_engine::volkare::{initiate_volkare_attack, VolkareAttackOptions};
use mk_engine::volkare_coop::{initiate_volkare_cooperative_defense, VolkareCoopDefenseOptions};
use mk_types::enums::{
    BasicManaColor, Hero, ManaColor, PvpArtifactLocation, PvpCombatPhase, PvpDefenderAttendance,
    PvpSubPhase, RoundPhase, SidewaysAs, SiteType, TimeOfDay, UnitState,
};
use mk_types::hex::HexCoord;
use mk_types::ids::{CardId, SkillId, SourceDieId, TacticId, UnitId, UnitInstanceId};
use mk_types::legal_action::{LegalAction, TacticDecisionData, VolkareAttackDecision};
use mk_types::state::{
    BannerAttachment, GameState, ManaToken, ManaTokenSource, PlayerState, PlayerUnit, SourceDie,
    VolkareCoopDistributionEntry, VolkareFleeConsequence,
};

fn apply_ok(
    state: &mut GameState,
    undo: &mut UndoStack,
    player_idx: usize,
    action: &LegalAction,
) {
    let epoch = state.action_epoch;
    apply_checked_action(state, undo, player_idx, action, epoch).unwrap_or_else(|err| {
        let avail = enumerate_legal_actions_with_undo(state, player_idx, undo).actions;
        panic!(
            "expected legal action {action:?} for seat {player_idx} to succeed, got {err:?}; available={avail:?}"
        )
    });
}

fn play_first_card_sideways(state: &mut GameState, undo: &mut UndoStack, player_idx: usize) {
    let card_id = state.players[player_idx].hand[0].clone();
    apply_ok(
        state,
        undo,
        player_idx,
        &LegalAction::PlayCardSideways {
            hand_index: 0,
            card_id,
            sideways_as: SidewaysAs::Move,
        },
    );
}

fn legal_actions(state: &GameState, undo: &UndoStack, player_idx: usize) -> Vec<LegalAction> {
    enumerate_legal_actions_with_undo(state, player_idx, undo).actions
}

fn select_tactics_for_order(
    state: &mut GameState,
    undo: &mut UndoStack,
    tactic_for_p0: &str,
    tactic_for_p1: &str,
) {
    for _ in 0..2 {
        assert_eq!(state.round_phase, RoundPhase::TacticsSelection);
        let selector_id = state
            .current_tactic_selector
            .clone()
            .expect("current tactic selector");
        let sel_idx = state
            .players
            .iter()
            .position(|p| p.id == selector_id)
            .expect("selector player index");
        let tactic_id = if sel_idx == 0 {
            tactic_for_p0
        } else {
            tactic_for_p1
        };
        apply_ok(
            state,
            undo,
            sel_idx,
            &LegalAction::SelectTactic {
                tactic_id: TacticId::from(tactic_id),
            },
        );
    }
    assert_eq!(state.round_phase, RoundPhase::PlayerTurns);
}

fn make_die(id: &str, color: ManaColor) -> SourceDie {
    SourceDie {
        id: SourceDieId::from(id),
        color,
        is_depleted: false,
        taken_by_player_id: None,
    }
}

fn make_unit(instance_id: &str, unit_id: &str, level: u8, wounded: bool) -> PlayerUnit {
    PlayerUnit {
        instance_id: UnitInstanceId::from(instance_id),
        unit_id: UnitId::from(unit_id),
        level,
        state: UnitState::Ready,
        wounded,
        poisoned: false,
        used_resistance_this_combat: false,
        used_ability_indices: Vec::new(),
        mana_token: None,
    }
}

fn effective_command_slots(player: &PlayerState) -> usize {
    let base = get_level_stats(player.level).command_slots as usize;
    let banner_slots = player
        .attached_banners
        .iter()
        .filter(|b| b.banner_id.as_str() == CARD_BANNER_OF_COMMAND)
        .count();
    base + banner_slots
}

fn active_seat(state: &GameState) -> usize {
    let id = interactive_player_id(state).expect("interactive player id");
    state
        .players
        .iter()
        .position(|p| p.id == *id)
        .expect("interactive player in players")
}

/// Complete an active Volkare combat leg (passing RangedSiege, Block, assigning all damage
/// to Hero, passing Attack) via checked legal actions until combat ends.
fn finish_active_combat_passively(state: &mut GameState, undo: &mut UndoStack, player_idx: usize) {
    for _ in 0..32 {
        if state.combat.is_none() {
            return;
        }
        let actions = legal_actions(state, undo, player_idx);
        let next = actions
            .iter()
            .find(|a| matches!(a, LegalAction::AssignDamageToHero { .. }))
            .or_else(|| actions.iter().find(|a| matches!(a, LegalAction::EndCombatPhase)))
            .cloned()
            .unwrap_or_else(|| panic!("no passive combat step available; actions={actions:?}"));
        apply_ok(state, undo, player_idx, &next);
    }
    assert!(
        state.combat.is_none(),
        "combat should have ended after passive resolution"
    );
}

// =============================================================================
// 1. Motivation cross-player cooldown lockout (skills/activation.rs:221-232)
// =============================================================================

fn run_motivation_cross_player_scenario(p0_skill_to_use: &str) -> (GameState, UndoStack) {
    let mut state = create_multiplayer_game(
        42,
        &[Hero::Arythea, Hero::Tovak],
        full_conquest_2p(),
        SCENARIO_FULL_CONQUEST_2P,
    );
    let mut undo = UndoStack::new();
    select_tactics_for_order(&mut state, &mut undo, TACTIC_EARLY_BIRD, TACTIC_GREAT_START);

    // Give P0 both Arythea Motivation and Arythea Dark Fire Magic (OncePerRound),
    // and give P1 Tovak's Motivation (unused, face-up).
    state.players[0]
        .skills
        .push(SkillId::from(SKILL_ARYTHEA_MOTIVATION));
    state.players[0]
        .skills
        .push(SkillId::from(SKILL_ARYTHEA_DARK_FIRE_MAGIC));
    state.players[1]
        .skills
        .push(SkillId::from(SKILL_TOVAK_MOTIVATION));

    // P0 activates the chosen OncePerRound skill on Turn 1.
    apply_ok(
        &mut state,
        &mut undo,
        0,
        &LegalAction::UseSkill {
            skill_id: SkillId::from(p0_skill_to_use),
        },
    );
    // Dark Fire Magic opens a Red/Black mana choice; resolve it if pending.
    if state.players[0].pending.has_active() {
        apply_ok(
            &mut state,
            &mut undo,
            0,
            &LegalAction::ResolveChoice { choice_index: 0 },
        );
    }

    // Play 1 card sideways and end P0's turn so P1's Turn 1 begins.
    play_first_card_sideways(&mut state, &mut undo, 0);
    apply_ok(&mut state, &mut undo, 0, &LegalAction::EndTurn);
    assert_eq!(active_seat(&state), 1, "P1 should now be active");
    (state, undo)
}

#[test]
fn control_non_motivation_once_per_round_skill_by_p0_allows_p1_motivation() {
    let (mut state, mut undo) = run_motivation_cross_player_scenario(SKILL_ARYTHEA_DARK_FIRE_MAGIC);
    let p1_use_motivation = LegalAction::UseSkill {
        skill_id: SkillId::from(SKILL_TOVAK_MOTIVATION),
    };
    assert!(
        legal_actions(&state, &undo, 1).contains(&p1_use_motivation),
        "Control: P1 must be offered their own Motivation after P0 used a non-Motivation OncePerRound skill"
    );
    let hand_before = state.players[1].hand.len();
    apply_ok(&mut state, &mut undo, 1, &p1_use_motivation);
    assert_eq!(state.players[1].hand.len(), hand_before + 2);
}

#[test]
fn bug_motivation_used_by_p0_locks_out_p1_motivation_all_round() {
    // Printed rule (docs/reference/skills.md lines 29/47/65/83/101, #308/#318):
    // Motivation restricts *you* from using another Motivation skill until the end of your next
    // turn; it never prevents a *different player* from using their own Motivation skill.
    let (state, undo) = run_motivation_cross_player_scenario(SKILL_ARYTHEA_MOTIVATION);
    let p1_use_motivation = LegalAction::UseSkill {
        skill_id: SkillId::from(SKILL_TOVAK_MOTIVATION),
    };
    let p1_actions = legal_actions(&state, &undo, 1);
    assert!(
        p1_actions.contains(&p1_use_motivation),
        "P1 must still be able to use their own face-up Motivation skill on Turn 2 after P0 used P0's Motivation; got p1_actions={p1_actions:?}"
    );
}

// =============================================================================
// 2. PvP StealPvpArtifact stealing Banner of Command from wounded unit (pvp.rs:3014-3030)
// =============================================================================

fn setup_pvp_melee_assign_damage_with_two_wounded_banner_units() -> (GameState, UndoStack) {
    let mut state = create_multiplayer_game(
        42,
        &[Hero::Arythea, Hero::Tovak],
        full_conquest_2p(),
        SCENARIO_FULL_CONQUEST_2P,
    );
    let mut undo = UndoStack::new();
    select_tactics_for_order(&mut state, &mut undo, TACTIC_EARLY_BIRD, TACTIC_GREAT_START);

    // Find a safe non-exempt Plains/Hills hex adjacent to Portal (0,0).
    let portal = HexCoord::new(0, 0);
    let battle_hex = portal
        .neighbors()
        .into_iter()
        .find(|&coord| {
            state.map.hexes.get(&coord.key()).is_some_and(|h| {
                h.site.is_none()
                    && h.enemies.is_empty()
                    && mk_engine::movement::get_terrain_cost(h.terrain, TimeOfDay::Day).is_some()
            })
        })
        .expect("passable adjacent hex to portal");

    // Place P1 (Level 1, 1 base Command token) on battle_hex with 2 wounded units:
    // - UNIT_PEASANTS with CARD_BANNER_OF_GLORY (occupies normal Command token #1)
    // - UNIT_FORESTERS with CARD_BANNER_OF_COMMAND (occupies Banner of Command slot #2)
    // Pre-steal invariant holds: units.len() == 2 == effective_command_slots(p1).
    state.players[1].position = Some(battle_hex);
    state.players[1].units.clear();
    state.players[1]
        .units
        .push(make_unit("u_peasants", UNIT_PEASANTS, 1, true));
    state.players[1]
        .units
        .push(make_unit("u_foresters", UNIT_FORESTERS, 1, true));
    state.players[1].attached_banners.clear();
    state.players[1].attached_banners.push(BannerAttachment {
        banner_id: CardId::from(CARD_BANNER_OF_GLORY),
        unit_instance_id: UnitInstanceId::from("u_peasants"),
        is_used_this_round: false,
    });
    state.players[1].attached_banners.push(BannerAttachment {
        banner_id: CardId::from(CARD_BANNER_OF_COMMAND),
        unit_instance_id: UnitInstanceId::from("u_foresters"),
        is_used_this_round: false,
    });
    assert_eq!(state.players[1].units.len(), 2);
    assert_eq!(effective_command_slots(&state.players[1]), 2);

    // Give P0 movement + Melee Attack 5 (Rage powered = 4 + 1 sideways Attack = 5) and Red mana.
    state.players[0].move_points = 5;
    state.players[0].hand = vec![CardId::from(CARD_RAGE), CardId::from(CARD_MARCH)];
    state.players[0].pure_mana.push(ManaToken {
        color: ManaColor::Red,
        source: ManaTokenSource::Effect,
        cannot_power_spells: false,
    });

    // Move P0 onto P1's hex and initiate PvP via checked actions to enter PvP DefenderAttendance.
    let move_action = legal_actions(&state, &undo, 0)
        .into_iter()
        .find(|a| matches!(a, LegalAction::Move { target, .. } if *target == battle_hex))
        .expect("Move onto P1's hex");
    apply_ok(&mut state, &mut undo, 0, &move_action);
    let p1_id = state.players[1].id.clone();
    apply_ok(
        &mut state,
        &mut undo,
        0,
        &LegalAction::InitiatePvp {
            target_player_id: p1_id,
        },
    );
    assert_eq!(
        state.pvp_combat.as_ref().map(|p| p.phase),
        Some(PvpCombatPhase::DefenderAttendance)
    );

    // P1 chooses Partial Attendance; both pass RangedSiege -> Melee (P0 attacks first).
    apply_ok(
        &mut state,
        &mut undo,
        1,
        &LegalAction::ChoosePvpAttendance {
            attendance: PvpDefenderAttendance::Partial,
        },
    );
    apply_ok(&mut state, &mut undo, 1, &LegalAction::EndCombatPhase);
    apply_ok(&mut state, &mut undo, 0, &LegalAction::EndCombatPhase);
    assert_eq!(
        state.pvp_combat.as_ref().map(|p| (p.phase, p.sub_phase)),
        Some((PvpCombatPhase::Melee, PvpSubPhase::Attack))
    );

    // P0 plays Rage powered (Attack 4) + March sideways as Attack 1 = Attack 5, resolves attack.
    let rage_powered = legal_actions(&state, &undo, 0)
        .into_iter()
        .find(|a| matches!(a, LegalAction::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_RAGE))
        .expect("PlayCardPowered(Rage) legal for P0");
    apply_ok(&mut state, &mut undo, 0, &rage_powered);
    if state.players[0].pending.has_active() {
        apply_ok(
            &mut state,
            &mut undo,
            0,
            &LegalAction::ResolveChoice { choice_index: 0 },
        );
    }
    apply_ok(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardSideways {
            hand_index: 0,
            card_id: CardId::from(CARD_MARCH),
            sideways_as: SidewaysAs::Attack,
        },
    );
    apply_ok(&mut state, &mut undo, 0, &LegalAction::ResolveAttack);
    // P1 passes Block -> P0 enters Melee AssignDamage with 5 damage.
    apply_ok(&mut state, &mut undo, 1, &LegalAction::EndCombatPhase);
    assert_eq!(
        state.pvp_combat.as_ref().map(|p| (p.phase, p.sub_phase)),
        Some((PvpCombatPhase::Melee, PvpSubPhase::AssignDamage))
    );
    (state, undo)
}

#[test]
fn control_pvp_steal_banner_of_glory_keeps_wounded_unit_within_command_limit() {
    let (mut state, mut undo) = setup_pvp_melee_assign_damage_with_two_wounded_banner_units();
    apply_ok(
        &mut state,
        &mut undo,
        0,
        &LegalAction::StealPvpArtifact {
            card_id: CardId::from(CARD_BANNER_OF_GLORY),
            location: PvpArtifactLocation::WoundedUnit,
            unit_instance_id: Some(UnitInstanceId::from("u_peasants")),
        },
    );
    assert!(
        state.players[0]
            .discard
            .contains(&CardId::from(CARD_BANNER_OF_GLORY)),
        "Control: P0 receives stolen Banner of Glory in discard"
    );
    assert_eq!(state.players[1].units.len(), 2);
    assert_eq!(effective_command_slots(&state.players[1]), 2);
    assert!(
        state.players[1].units.len() <= effective_command_slots(&state.players[1]),
        "Control: stealing Banner of Glory preserves Command limit invariant (2 <= 2)"
    );
}

#[test]
fn bug_pvp_steal_banner_of_command_leaves_wounded_unit_above_command_limit() {
    // Lost Legion p.5 / Compendium S1 & base Command Limit rule:
    // Banner of Command replaces a Command token on its assigned unit. When another player steals
    // Banner of Command from that wounded unit in PvP, the unit loses its Command slot and must
    // be disbanded immediately (never leaving blocker.units.len() > effective_command_slots).
    let (mut state, mut undo) = setup_pvp_melee_assign_damage_with_two_wounded_banner_units();
    apply_ok(
        &mut state,
        &mut undo,
        0,
        &LegalAction::StealPvpArtifact {
            card_id: CardId::from(CARD_BANNER_OF_COMMAND),
            location: PvpArtifactLocation::WoundedUnit,
            unit_instance_id: Some(UnitInstanceId::from("u_foresters")),
        },
    );
    assert!(
        state.players[0]
            .discard
            .contains(&CardId::from(CARD_BANNER_OF_COMMAND)),
        "P0 receives stolen Banner of Command in discard"
    );
    let slots = effective_command_slots(&state.players[1]);
    let unit_count = state.players[1].units.len();
    assert!(
        unit_count <= slots
            && !state.players[1]
                .units
                .iter()
                .any(|u| u.instance_id.as_str() == "u_foresters"),
        "Stealing Banner of Command from wounded u_foresters must disband it and preserve Command limit; got units={unit_count}, effective_command_slots={slots}"
    );
}

// =============================================================================
// 3. PvP DefenderAttendance omits Midnight Meditation (legal_actions/mod.rs:176-197)
//    100% pure from_setup trace (ZERO injected state!)
// =============================================================================

fn reach_night_round2_pvp_from_setup(p1_night_tactic: &str) -> (GameState, UndoStack) {
    let mut state = create_multiplayer_game(
        42,
        &[Hero::Arythea, Hero::Tovak],
        full_conquest_2p(),
        SCENARIO_FULL_CONQUEST_2P,
    );
    let mut undo = UndoStack::new();

    // Round 1 (Day): P1 goes first (Early Bird), P0 goes second (The Right Moment).
    select_tactics_for_order(
        &mut state,
        &mut undo,
        TACTIC_THE_RIGHT_MOMENT,
        TACTIC_EARLY_BIRD,
    );

    let portal = HexCoord::new(0, 0);
    let mut p1_target_hex: Option<HexCoord> = None;

    // Burn Round 1 purely via checked actions: P1 moves 1 step off Portal onto a safe adjacent
    // non-exempt hex so P0 (staying on Portal) can step onto P1's hex on Turn 1 of Night Round 2.
    for _step in 0..400 {
        if state.round == 2 && state.round_phase == RoundPhase::TacticsSelection {
            break;
        }
        let seat = active_seat(&state);
        let actions = legal_actions(&state, &undo, seat);

        // First move P1 off Portal to an adjacent non-exempt empty safe hex (keep P0 on Portal).
        if seat == 1 && p1_target_hex.is_none() {
            if let Some(mv) = actions.iter().find(|a| {
                matches!(
                    a,
                    LegalAction::Move { target, .. }
                        if *target != portal
                            && target.distance(portal) == 1
                            && state.map.hexes.get(&target.key()).is_some_and(|h| {
                                h.site.is_none() && h.enemies.is_empty()
                            })
                )
            }) {
                if let LegalAction::Move { target, .. } = *mv {
                    p1_target_hex = Some(target);
                }
                apply_ok(&mut state, &mut undo, seat, mv);
                continue;
            }
        }

        // Burn cards fast so decks empty and Round 1 finishes cleanly.
        let chosen = actions
            .iter()
            .find(|a| matches!(a, LegalAction::AnnounceEndOfRound))
            .or_else(|| actions.iter().find(|a| matches!(a, LegalAction::ForfeitTurn)))
            .or_else(|| actions.iter().find(|a| matches!(a, LegalAction::DeclinePlunder)))
            .or_else(|| {
                actions.iter().find(|a| {
                    matches!(
                        a,
                        LegalAction::PlayCardSideways {
                            sideways_as: SidewaysAs::Move,
                            ..
                        }
                    )
                })
            })
            .or_else(|| actions.iter().find(|a| matches!(a, LegalAction::CompleteRest { .. })))
            .or_else(|| actions.iter().find(|a| matches!(a, LegalAction::EndTurn)))
            .or_else(|| actions.iter().find(|a| matches!(a, LegalAction::DeclareRest)))
            .cloned()
            .unwrap_or_else(|| panic!("stuck advancing Round 1 for seat {seat}; actions={actions:?}"));

        apply_ok(&mut state, &mut undo, seat, &chosen);
    }

    assert_eq!(state.round, 2, "must reach Round 2 purely from_setup");
    assert_eq!(state.time_of_day, TimeOfDay::Night);
    assert_eq!(state.round_phase, RoundPhase::TacticsSelection);
    let p1_hex = p1_target_hex.expect("P1 must have stepped off Portal in Round 1");
    assert_eq!(state.players[0].position, Some(portal));
    assert_eq!(state.players[1].position, Some(p1_hex));

    // Round 2 (Night): P0 picks From The Dusk (#1), P1 picks the tested Night tactic.
    select_tactics_for_order(&mut state, &mut undo, TACTIC_FROM_THE_DUSK, p1_night_tactic);
    assert_eq!(active_seat(&state), 0, "P0 acts first in Night Round 2");

    // P0 plays Move cards until moving onto P1's adjacent hex and initiating PvP DefenderAttendance.
    let p1_id = state.players[1].id.clone();
    for _ in 0..10 {
        if state.pvp_combat.is_some() {
            break;
        }
        let actions = legal_actions(&state, &undo, 0);
        if actions.contains(&LegalAction::InitiatePvp {
            target_player_id: p1_id.clone(),
        }) {
            apply_ok(
                &mut state,
                &mut undo,
                0,
                &LegalAction::InitiatePvp {
                    target_player_id: p1_id.clone(),
                },
            );
            break;
        }
        if let Some(mv) = actions
            .iter()
            .find(|a| matches!(a, LegalAction::Move { target, .. } if *target == p1_hex))
            .cloned()
        {
            apply_ok(&mut state, &mut undo, 0, &mv);
            continue;
        }
        let play_move = actions
            .iter()
            .find(|a| {
                matches!(
                    a,
                    LegalAction::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_MARCH
                )
            })
            .or_else(|| {
                actions.iter().find(|a| {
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
            .unwrap_or_else(|| panic!("P0 needs Move to step onto P1's hex; actions={actions:?}"));
        apply_ok(&mut state, &mut undo, 0, &play_move);
    }

    assert_eq!(
        state.pvp_combat.as_ref().map(|p| p.phase),
        Some(PvpCombatPhase::DefenderAttendance),
        "P0 moving onto P1 must enter PvP DefenderAttendance purely from_setup"
    );
    (state, undo)
}

#[test]
fn control_pvp_defender_attendance_offers_sparing_power_from_setup() {
    let (state, undo) = reach_night_round2_pvp_from_setup(TACTIC_SPARING_POWER);
    let p1_actions = legal_actions(&state, &undo, 1);
    assert!(
        p1_actions.iter().any(|a| matches!(
            a,
            LegalAction::ResolveTacticDecision {
                data: TacticDecisionData::SparingPowerStash | TacticDecisionData::SparingPowerTake
            }
        )),
        "Control: Sparing Power ('before the start of each of your turns') is offered in PvP DefenderAttendance; got {p1_actions:?}"
    );
}

#[test]
fn bug_pvp_defender_attendance_omits_midnight_meditation_from_setup() {
    // Rulebook PvP §3 (lines 951-952) & A Player's Turn §1a/§1e (lines 356-365) &
    // docs/reference/tactics.md line 36 (Midnight Meditation: "One time this Night, before any of
    // your turns, you may shuffle up to 5 cards (including Wounds) from your hand back into your
    // Deed deck and then draw that many cards. Then, flip this card face down.")
    let (state, undo) = reach_night_round2_pvp_from_setup(TACTIC_MIDNIGHT_MEDITATION);
    let p1_actions = legal_actions(&state, &undo, 1);
    assert!(
        p1_actions.contains(&LegalAction::ActivateTactic),
        "Defender holding unflipped Midnight Meditation ('before any of your turns') must be offered ActivateTactic during PvP DefenderAttendance; got {p1_actions:?}"
    );
}

// =============================================================================
// 4. cleanup_limited_combat_turn drops Source Opening owner crystal (end_turn.rs:1161-1180)
// =============================================================================

fn setup_volkare_source_opening_defense() -> (GameState, UndoStack) {
    let mut state = create_multiplayer_game(
        42,
        &[Hero::Goldyx, Hero::Tovak],
        volkares_return_2p(),
        SCENARIO_VOLKARES_RETURN_2P,
    );
    let mut undo = UndoStack::new();
    select_tactics_for_order(&mut state, &mut undo, TACTIC_EARLY_BIRD, TACTIC_GREAT_START);

    // Ensure P0 (Goldyx) is active on Turn 1, owns Source Opening, and starts with 0 White crystals.
    let p0_id = state.players[0].id.clone();
    let p0_slot = state
        .turn_order
        .iter()
        .position(|id| *id == p0_id)
        .expect("P0 in turn_order");
    state.current_player_index = p0_slot as u32;
    state.players[0]
        .skills
        .push(SkillId::from(SKILL_GOLDYX_SOURCE_OPENING));
    state.players[0].crystals.white = 0;

    // Seed Source with 1 Gold + 2 White dice so both Limited (1 White extra die) and Full Turn
    // (Gold normal die + White Source Opening extra die) spend a basic White Source die cleanly
    // in RangedSiege before taking any combat damage.
    state.source.dice = vec![
        make_die("die_gold", ManaColor::Gold),
        make_die("die_white_1", ManaColor::White),
        make_die("die_white_2", ManaColor::White),
    ];

    // Goldyx activates Source Opening (skip reroll -> places skill in interactive_skill_center).
    apply_ok(
        &mut state,
        &mut undo,
        0,
        &LegalAction::UseSkill {
            skill_id: SkillId::from(SKILL_GOLDYX_SOURCE_OPENING),
        },
    );
    apply_ok(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ResolveChoice { choice_index: 0 },
    );
    assert!(
        state
            .interactive_skill_center
            .iter()
            .any(|p| p.skill_id.as_str() == SKILL_GOLDYX_SOURCE_OPENING),
        "Source Opening must be placed in interactive_skill_center"
    );

    // Give P1 two Swiftness cards (powered with White mana in RangedSiege -> Ranged Attack 3) + March.
    state.players[1].hand = vec![
        CardId::from(CARD_SWIFTNESS),
        CardId::from(CARD_SWIFTNESS),
        CardId::from(CARD_MARCH),
    ];
    state.players[1].pure_mana.clear();
    state.players[1].crystals.white = 0;

    // Keep 1 troop in Volkare's army for clean fast combat resolution, and initiate Volkare attack on P1.
    if let Some(ref mut v) = state.volkare {
        if let Some(ref mut army) = v.army {
            army.tokens.truncate(1);
        }
    }
    let volkare_slot = state
        .turn_order
        .iter()
        .position(|id| id.as_str() == mk_engine::volkare::VOLKARE_ACTOR_ID)
        .expect("Volkare in turn_order");
    state.current_player_index = volkare_slot as u32;

    let mut opts = VolkareAttackOptions::standard(&state, 1, VolkareFleeConsequence::None)
        .expect("valid Volkare attack options");
    opts.can_flee = false;
    initiate_volkare_attack(&mut state, opts).expect("initiate Volkare attack on P1");
    (state, undo)
}

#[test]
fn control_volkare_full_turn_grants_source_opening_owner_crystal() {
    let (mut state, mut undo) = setup_volkare_source_opening_defense();

    // P1 chooses Full Turn, returns Goldyx's Source Opening, and in RangedSiege spends the
    // normal Source die + Source Opening basic White die on two Swiftness powered plays.
    apply_ok(
        &mut state,
        &mut undo,
        1,
        &LegalAction::ResolveVolkareAttack {
            decision: VolkareAttackDecision::FaceVolkareFullTurn,
        },
    );
    apply_ok(
        &mut state,
        &mut undo,
        1,
        &LegalAction::ReturnInteractiveSkill {
            skill_id: SkillId::from(SKILL_GOLDYX_SOURCE_OPENING),
        },
    );
    apply_ok(
        &mut state,
        &mut undo,
        1,
        &LegalAction::PlayCardPowered {
            hand_index: 0,
            card_id: CardId::from(CARD_SWIFTNESS),
            mana_color: Some(BasicManaColor::White),
        },
    );
    if state.players[1].pending.has_active() {
        apply_ok(
            &mut state,
            &mut undo,
            1,
            &LegalAction::ResolveChoice { choice_index: 0 },
        );
    }
    apply_ok(
        &mut state,
        &mut undo,
        1,
        &LegalAction::PlayCardPowered {
            hand_index: 0,
            card_id: CardId::from(CARD_SWIFTNESS),
            mana_color: Some(BasicManaColor::White),
        },
    );
    if state.players[1].pending.has_active() {
        apply_ok(
            &mut state,
            &mut undo,
            1,
            &LegalAction::ResolveChoice { choice_index: 0 },
        );
    }
    finish_active_combat_passively(&mut state, &mut undo, 1);
    apply_ok(&mut state, &mut undo, 1, &LegalAction::EndTurn);
    // Resolve SourceOpeningReroll prompt.
    apply_ok(
        &mut state,
        &mut undo,
        1,
        &LegalAction::ResolveSourceOpeningReroll { reroll: true },
    );
    assert_eq!(
        state.players[0].crystals.white, 1,
        "Control: Goldyx must receive 1 White crystal when P1 uses Source Opening extra die in Volkare Full Turn"
    );
}

#[test]
fn control_pvp_partial_attendance_grants_source_opening_owner_crystal() {
    // Control #2: PvP Partial Attendance is ALSO out-of-turn limited combat (base Source allowance = 0,
    // no EndTurn phase), and pvp.rs:3691-3724 properly settles Goldyx's crystal without pausing!
    let mut state = create_multiplayer_game(
        42,
        &[Hero::Goldyx, Hero::Tovak],
        full_conquest_2p(),
        SCENARIO_FULL_CONQUEST_2P,
    );
    let mut undo = UndoStack::new();
    select_tactics_for_order(&mut state, &mut undo, TACTIC_EARLY_BIRD, TACTIC_GREAT_START);

    let portal = HexCoord::new(0, 0);
    let battle_hex = portal
        .neighbors()
        .into_iter()
        .find(|&coord| {
            state.map.hexes.get(&coord.key()).is_some_and(|h| {
                h.site.is_none()
                    && h.enemies.is_empty()
                    && mk_engine::movement::get_terrain_cost(h.terrain, TimeOfDay::Day).is_some()
            })
        })
        .expect("adjacent safe hex");

    state.players[0]
        .skills
        .push(SkillId::from(SKILL_GOLDYX_SOURCE_OPENING));
    state.players[0].crystals.red = 0;
    state.players[0].move_points = 5;
    state.players[1].position = Some(battle_hex);
    state.players[1].hand = vec![CardId::from(CARD_RAGE), CardId::from(CARD_MARCH)];
    state.players[1].pure_mana.clear();
    state.players[1].crystals.red = 0;
    state.source.dice = vec![make_die("die_red_pvp", ManaColor::Red)];

    // Goldyx activates Source Opening -> places in center, then moves onto P1 to trigger PvP.
    apply_ok(
        &mut state,
        &mut undo,
        0,
        &LegalAction::UseSkill {
            skill_id: SkillId::from(SKILL_GOLDYX_SOURCE_OPENING),
        },
    );
    apply_ok(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ResolveChoice { choice_index: 0 },
    );
    let mv = legal_actions(&state, &undo, 0)
        .into_iter()
        .find(|a| matches!(a, LegalAction::Move { target, .. } if *target == battle_hex))
        .expect("Move onto P1's hex");
    apply_ok(&mut state, &mut undo, 0, &mv);
    let p1_id = state.players[1].id.clone();
    apply_ok(
        &mut state,
        &mut undo,
        0,
        &LegalAction::InitiatePvp {
            target_player_id: p1_id,
        },
    );

    // P1 chooses Partial Attendance (base Source allowance = 0), passes RangedSiege -> Melee.
    apply_ok(
        &mut state,
        &mut undo,
        1,
        &LegalAction::ChoosePvpAttendance {
            attendance: PvpDefenderAttendance::Partial,
        },
    );
    apply_ok(&mut state, &mut undo, 1, &LegalAction::EndCombatPhase);
    apply_ok(&mut state, &mut undo, 0, &LegalAction::EndCombatPhase);
    // Melee: P0 passes, P1 returns Source Opening, spends Red Source die on Rage powered, passes.
    apply_ok(&mut state, &mut undo, 0, &LegalAction::EndCombatPhase);
    apply_ok(
        &mut state,
        &mut undo,
        1,
        &LegalAction::ReturnInteractiveSkill {
            skill_id: SkillId::from(SKILL_GOLDYX_SOURCE_OPENING),
        },
    );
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
    // P1's pass is the 2nd consecutive pass in Melee -> ends PvP as a draw and runs
    // cleanup_partial_defender_on_combat_end.
    apply_ok(&mut state, &mut undo, 1, &LegalAction::EndCombatPhase);
    assert!(state.pvp_combat.is_none());
    assert_eq!(
        state.players[0].crystals.red, 1,
        "Control: PvP Partial Attendance grants Goldyx 1 Red crystal when defender spends Source Opening die"
    );
}

#[test]
fn bug_volkare_limited_combat_drops_source_opening_owner_crystal() {
    // Printed rule (docs/reference/skills.md line 88):
    // When another player returns Goldyx's Source Opening and spends the extra basic Source die,
    // Goldyx gains a crystal of that die's basic color.
    // In Volkare Limited Combat, the engine lets P1 return Source Opening and spend the extra White
    // Source die (mana.rs:217-223), but cleanup_limited_combat_turn -> cleanup_turn_without_draw
    // (end_turn.rs:1164-1166) deletes pending_source_opening_returns without granting the crystal!
    let (mut state, mut undo) = setup_volkare_source_opening_defense();
    // Replace Source with strictly White dice so P1 spends a basic White die via Source Opening.
    state.source.dice = vec![make_die("die_white_only", ManaColor::White)];

    apply_ok(
        &mut state,
        &mut undo,
        1,
        &LegalAction::ResolveVolkareAttack {
            decision: VolkareAttackDecision::FaceVolkareLimited,
        },
    );
    apply_ok(
        &mut state,
        &mut undo,
        1,
        &LegalAction::ReturnInteractiveSkill {
            skill_id: SkillId::from(SKILL_GOLDYX_SOURCE_OPENING),
        },
    );
    // P1 spends the basic White Source die unlocked by Goldyx's Source Opening right in RangedSiege.
    apply_ok(
        &mut state,
        &mut undo,
        1,
        &LegalAction::PlayCardPowered {
            hand_index: 0,
            card_id: CardId::from(CARD_SWIFTNESS),
            mana_color: Some(BasicManaColor::White),
        },
    );
    assert_eq!(
        state.players[1].used_die_ids,
        vec![SourceDieId::from("die_white_only")],
        "P1 must have spent the basic White Source die via Source Opening"
    );

    // End Limited Combat -> runs cleanup_limited_combat_turn.
    finish_active_combat_passively(&mut state, &mut undo, 1);
    assert_eq!(
        state.players[0].crystals.white, 1,
        "Goldyx must receive 1 White crystal after P1 returned Source Opening and spent the White Source die in Volkare Limited Combat"
    );
}

// =============================================================================
// 5. cleanup_limited_combat_turn discards Powered Mysterious Box instead of removing it
//    (end_turn.rs:1174-1177 vs apply_mysterious_box_cleanup at end_turn.rs:351)
// =============================================================================

fn run_volkare_mysterious_box_powered(decision: VolkareAttackDecision) -> GameState {
    let mut state = create_multiplayer_game(
        42,
        &[Hero::Goldyx, Hero::Tovak],
        volkares_return_2p(),
        SCENARIO_VOLKARES_RETURN_2P,
    );
    let mut undo = UndoStack::new();
    select_tactics_for_order(&mut state, &mut undo, TACTIC_EARLY_BIRD, TACTIC_GREAT_START);

    // Put CARD_RUBY_RING at top of artifact_deck (index 0): Powered effect grants EndlessMana
    // immediately in combat with zero follow-up choices.
    state
        .decks
        .artifact_deck
        .insert(0, CardId::from(CARD_RUBY_RING));
    state.players[1].hand = vec![CardId::from(CARD_MYSTERIOUS_BOX), CardId::from(CARD_MARCH)];

    if let Some(ref mut v) = state.volkare {
        if let Some(ref mut army) = v.army {
            army.tokens.truncate(1);
        }
    }
    let volkare_slot = state
        .turn_order
        .iter()
        .position(|id| id.as_str() == mk_engine::volkare::VOLKARE_ACTOR_ID)
        .expect("Volkare in turn_order");
    state.current_player_index = volkare_slot as u32;

    let mut opts = VolkareAttackOptions::standard(&state, 1, VolkareFleeConsequence::None)
        .expect("valid Volkare attack options");
    opts.can_flee = false;
    initiate_volkare_attack(&mut state, opts).expect("initiate Volkare attack on P1");

    apply_ok(
        &mut state,
        &mut undo,
        1,
        &LegalAction::ResolveVolkareAttack { decision },
    );
    // Play Mysterious Box in RangedSiege and choose Powered effect (choice_index: 1).
    apply_ok(
        &mut state,
        &mut undo,
        1,
        &LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_MYSTERIOUS_BOX),
        },
    );
    apply_ok(
        &mut state,
        &mut undo,
        1,
        &LegalAction::ResolveChoice { choice_index: 1 },
    );
    finish_active_combat_passively(&mut state, &mut undo, 1);

    if decision == VolkareAttackDecision::FaceVolkareFullTurn {
        apply_ok(&mut state, &mut undo, 1, &LegalAction::EndTurn);
    }
    state
}

#[test]
fn control_volkare_full_turn_removes_powered_mysterious_box() {
    let state = run_volkare_mysterious_box_powered(VolkareAttackDecision::FaceVolkareFullTurn);
    assert!(
        state.players[1]
            .removed_cards
            .contains(&CardId::from(CARD_MYSTERIOUS_BOX)),
        "Control: Powered Mysterious Box in Volkare Full Turn is thrown away into removed_cards"
    );
    assert!(
        !state.players[1]
            .discard
            .contains(&CardId::from(CARD_MYSTERIOUS_BOX)),
        "Control: Powered Mysterious Box must not enter discard"
    );
}

#[test]
fn bug_volkare_limited_combat_discards_powered_mysterious_box() {
    // Rulebook (Deed Cards / Artifacts) & docs/reference/artifacts.md:
    // Using the powered/strong effect of an Artifact (including via Mysterious Box) requires
    // throwing the Artifact away (removed_cards), never keeping it in discard for future rounds.
    // pvp.rs:3730 properly calls apply_mysterious_box_cleanup for Partial PvP, whereas
    // cleanup_limited_combat_turn (end_turn.rs:1175) calls return_box_artifact + discard play_area.
    let state = run_volkare_mysterious_box_powered(VolkareAttackDecision::FaceVolkareLimited);
    assert!(
        state.players[1]
            .removed_cards
            .contains(&CardId::from(CARD_MYSTERIOUS_BOX))
            && !state.players[1]
                .discard
                .contains(&CardId::from(CARD_MYSTERIOUS_BOX)),
        "Powered Mysterious Box used in Volkare Limited Combat must be thrown away into removed_cards (not discard); removed={:?}, discard={:?}",
        state.players[1].removed_cards,
        state.players[1].discard
    );
}

// =============================================================================
// 6. Single-defender VolkareAttack allows FaceVolkareFullTurn with only Wounds in hand
//    (legal_actions/pending.rs:149-160, volkare.rs:614-621)
// =============================================================================

fn setup_volkare_all_wounds_defender(cooperative: bool) -> (GameState, UndoStack) {
    let mut state = create_multiplayer_game(
        42,
        &[Hero::Goldyx, Hero::Tovak],
        volkares_return_2p(),
        SCENARIO_VOLKARES_RETURN_2P,
    );
    let mut undo = UndoStack::new();
    select_tactics_for_order(&mut state, &mut undo, TACTIC_EARLY_BIRD, TACTIC_GREAT_START);

    let combat_hex = HexCoord::new(0, 0);
    state.players[1].position = Some(combat_hex);
    state.players[1].hand = vec![CardId::from(CARD_WOUND), CardId::from(CARD_WOUND)];
    let volkare_slot = state
        .turn_order
        .iter()
        .position(|id| id.as_str() == mk_engine::volkare::VOLKARE_ACTOR_ID)
        .expect("Volkare in turn_order");
    state.current_player_index = volkare_slot as u32;

    if cooperative {
        state.players[0].position = Some(combat_hex);
        initiate_volkare_cooperative_defense(
            &mut state,
            VolkareCoopDefenseOptions {
                defender_player_idxs: vec![0, 1],
                combat_hex_coord: combat_hex,
            },
        )
        .expect("initiate cooperative Volkare defense");

        // Coordinator proposes a split assigning 0 tokens to P0 and all tokens to P1 so P1 enters
        // VolkareCoopPhase::AwaitingAttention directly after accepting.
        let coord_idx = active_seat(&state);
        let prop = legal_actions(&state, &undo, coord_idx)
            .into_iter()
            .find(|a| {
                matches!(
                    a,
                    LegalAction::ProposeVolkareCoop { distribution, .. }
                        if distribution.iter().any(|e: &VolkareCoopDistributionEntry| {
                            e.player_idx == 1 && e.elite_count + e.common_count > 0
                        })
                        && distribution.iter().any(|e: &VolkareCoopDistributionEntry| {
                            e.player_idx == 0 && e.elite_count + e.common_count == 0
                        })
                )
            })
            .expect("proposal assigning all troops to P1");
        apply_ok(&mut state, &mut undo, coord_idx, &prop);
        if state
            .pending_volkare_coop
            .as_ref()
            .is_some_and(|c| c.phase == mk_types::state::VolkareCoopPhase::AwaitingResponses)
        {
            let responder = active_seat(&state);
            apply_ok(
                &mut state,
                &mut undo,
                responder,
                &LegalAction::RespondToVolkareCoop { accept: true },
            );
        }
    } else {
        let mut opts = VolkareAttackOptions::standard(&state, 1, VolkareFleeConsequence::None)
            .expect("valid Volkare attack options");
        opts.can_flee = false;
        initiate_volkare_attack(&mut state, opts).expect("initiate single-defender Volkare attack");
    }
    (state, undo)
}

#[test]
fn control_coop_volkare_defense_blocks_full_turn_with_only_wounds() {
    let (state, undo) = setup_volkare_all_wounds_defender(true);
    let p1_actions = legal_actions(&state, &undo, 1);
    assert!(
        !p1_actions.contains(&LegalAction::ResolveVolkareAttack {
            decision: VolkareAttackDecision::FaceVolkareFullTurn
        }),
        "Control: Coop Volkare Defense properly forbids FaceVolkareFullTurn when hand has only Wounds; got {p1_actions:?}"
    );
    assert!(
        p1_actions.contains(&LegalAction::ResolveVolkareAttack {
            decision: VolkareAttackDecision::FaceVolkareLimited
        }),
        "Control: FaceVolkareLimited remains legal"
    );
}

#[test]
fn bug_single_defender_volkare_attack_allows_full_turn_with_only_wounds() {
    // Rulebook p.11 line 967 & Lost Legion "Attention to the Combat" (and docs/reference/volkare.md
    // line 67): a player may not fully attend combat / take their Full Turn in advance if they have
    // no non-Wound cards in hand. legal_actions/pending.rs:150-154 enforces this only for
    // cooperative Volkare defense and omits it for single-defender VolkareAttack.
    let (state, undo) = setup_volkare_all_wounds_defender(false);
    let p1_actions = legal_actions(&state, &undo, 1);
    assert!(
        !p1_actions.contains(&LegalAction::ResolveVolkareAttack {
            decision: VolkareAttackDecision::FaceVolkareFullTurn
        }),
        "Single-defender VolkareAttack must forbid FaceVolkareFullTurn when defender holds only Wounds; got {p1_actions:?}"
    );
}

// =============================================================================
// 7. Immediate extra turn (The Right Moment) skips Village PlunderDecision
//    (end_turn.rs:1566-1605 vs Rulebook "A Player's Turn" §1a lines 356-359)
// =============================================================================

fn run_village_next_turn(activate_right_moment: bool) -> (GameState, UndoStack) {
    // Place initial Countryside tiles and find an unconquered Village revealed at setup.
    let (mut state, village_coord) = (1u32..=100)
        .find_map(|seed| {
            let mut s = create_multiplayer_game(
                seed,
                &[Hero::Norowas, Hero::Tovak],
                full_conquest_2p(),
                SCENARIO_FULL_CONQUEST_2P,
            );
            place_initial_tiles(&mut s);
            let vc = s
                .map
                .hexes
                .values()
                .find(|h| {
                    h.site.as_ref().is_some_and(|site| {
                        site.site_type == SiteType::Village && !site.is_conquered && !site.is_burned
                    })
                })
                .map(|h| h.coord)?;
            Some((s, vc))
        })
        .expect("a Full Conquest 2P seed in 1..=100 reveals an unconquered Village after place_initial_tiles");
    let mut undo = UndoStack::new();
    // P1 goes first (Early Bird), P0 goes second (The Right Moment).
    select_tactics_for_order(
        &mut state,
        &mut undo,
        TACTIC_THE_RIGHT_MOMENT,
        TACTIC_EARLY_BIRD,
    );
    state.players[0].position = Some(village_coord);

    // P1 takes Turn 1 (play 1 card sideways, end turn) -> P0 starts Turn 1 on the Village.
    play_first_card_sideways(&mut state, &mut undo, 1);
    apply_ok(&mut state, &mut undo, 1, &LegalAction::EndTurn);

    // P0 declines plunder on Turn 1.
    apply_ok(&mut state, &mut undo, 0, &LegalAction::DeclinePlunder);

    if activate_right_moment {
        apply_ok(&mut state, &mut undo, 0, &LegalAction::ActivateTactic);
    }

    // P0 plays 1 card sideways and ends Turn 1.
    play_first_card_sideways(&mut state, &mut undo, 0);
    apply_ok(&mut state, &mut undo, 0, &LegalAction::EndTurn);

    if !activate_right_moment {
        // Control: let P1 take Turn 2 so P0 starts Turn 2 normally.
        play_first_card_sideways(&mut state, &mut undo, 1);
        apply_ok(&mut state, &mut undo, 1, &LegalAction::EndTurn);
    }

    assert_eq!(active_seat(&state), 0, "P0 must now be starting Turn 2");
    assert!(!state.players[0].deck.is_empty(), "P0 deck must be non-empty for plunder");
    (state, undo)
}

#[test]
fn control_normal_turn_transition_offers_village_plunder() {
    let (state, undo) = run_village_next_turn(false);
    let actions = legal_actions(&state, &undo, 0);
    assert!(
        actions.contains(&LegalAction::PlunderSite),
        "Control: normal turn start on unconquered Village offers PlunderSite; got {actions:?}"
    );
}

#[test]
fn bug_right_moment_extra_turn_skips_village_plunder() {
    // Rulebook "A Player's Turn" §1 & §1a (lines 356-359):
    // "Some Tactic cards, Skill tokens, and the village Description card offer you options that are
    // labeled as 'before your turn' or 'on another player's turn'... You may also use them between
    // any two of your turns, even if they immediately follow each other."
    let (state, undo) = run_village_next_turn(true);
    let actions = legal_actions(&state, &undo, 0);
    assert!(
        actions.contains(&LegalAction::PlunderSite),
        "Immediate extra turn via The Right Moment on unconquered Village must offer PlunderSite between consecutive turns; got {actions:?}"
    );
}

// =============================================================================
// 8. Clean control: Interactive center skill expires on immediate extra turn
// =============================================================================

#[test]
fn control_interactive_center_skill_expires_on_right_moment_extra_turn() {
    let mut state = create_multiplayer_game(
        42,
        &[Hero::Norowas, Hero::Tovak],
        full_conquest_2p(),
        SCENARIO_FULL_CONQUEST_2P,
    );
    let mut undo = UndoStack::new();
    select_tactics_for_order(
        &mut state,
        &mut undo,
        TACTIC_THE_RIGHT_MOMENT,
        TACTIC_EARLY_BIRD,
    );
    state.players[0]
        .skills
        .push(SkillId::from(SKILL_NOROWAS_PRAYER_OF_WEATHER));

    // P1 takes Turn 1 -> P0 starts Turn 1.
    play_first_card_sideways(&mut state, &mut undo, 1);
    apply_ok(&mut state, &mut undo, 1, &LegalAction::EndTurn);

    // P0 activates Prayer of Weather (placed in interactive_skill_center) + The Right Moment,
    // plays 1 card sideways, ends Turn 1 -> immediate Turn 2 must expire P0's center skill.
    apply_ok(
        &mut state,
        &mut undo,
        0,
        &LegalAction::UseSkill {
            skill_id: SkillId::from(SKILL_NOROWAS_PRAYER_OF_WEATHER),
        },
    );
    assert_eq!(state.interactive_skill_center.len(), 1);
    apply_ok(&mut state, &mut undo, 0, &LegalAction::ActivateTactic);
    play_first_card_sideways(&mut state, &mut undo, 0);
    apply_ok(&mut state, &mut undo, 0, &LegalAction::EndTurn);
    assert_eq!(active_seat(&state), 0);
    assert!(
        state.interactive_skill_center.is_empty(),
        "Control: interactive center skill must expire when owner begins immediate extra turn"
    );
}
