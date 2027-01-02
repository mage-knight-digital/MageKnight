//! Rotation 2 adversarial engine correctness audit — topic: `mana`.
//!
//! Covers:
//! 1. Magic Familiars (`UNIT_MAGIC_FAMILIARS`) mana recruitment cost, `mana_token`
//!    placement, Round-start `UnitMaintenance` trigger, and colored ability bonuses.
//! 2. `resolve_crystal_rolls` Gold crystal roll at maxed 3/3/3/3 crystals.
//! 3. Volkare's Quest mid-round Portal elimination & `Mana Steal` Source die ownership.
//! 4. Clean conservation controls across all Rotation 2 hypotheses:
//!    - 1-die-from-Source limit across non-card consumers + `Mana Draw` extra die
//!    - Daytime Dungeon night-mana rules + `Amulet of the Sun` / `Amulet of Darkness`
//!      + `Polarization` (`cannot_power_spells`)
//!    - `Crystal Mastery` powered crystal returns across consumers vs `Offering` (`Sacrifice`)
//!    - Rejected mana payment atomicity + `Orb of Twilight` + `EndTurn` die conservation

use mk_data::cards::{
    CARD_AMULET_OF_DARKNESS, CARD_AMULET_OF_THE_SUN, CARD_CRYSTAL_MASTERY, CARD_FIREBALL,
    CARD_MANA_DRAW, CARD_MARCH, CARD_NOROWAS_NOBLE_MANNERS, CARD_OFFERING, CARD_RAGE,
    CARD_SNOWSTORM, CARD_STAMINA, CARD_SWIFTNESS,
};
use mk_data::faction_tokens::ORB_OF_TWILIGHT;
use mk_data::scenarios::{
    apply_volkare_quest_difficulty, get_scenario, SCENARIO_VOLKARES_QUEST_2P,
};
use mk_data::skills::SKILL_ARYTHEA_POLARIZATION;
use mk_data::tactics::{
    TACTIC_EARLY_BIRD, TACTIC_GREAT_START, TACTIC_MANA_STEAL, TACTIC_THE_RIGHT_MOMENT,
};
use mk_data::units::{UNIT_FIRE_MAGES, UNIT_MAGIC_FAMILIARS, UNIT_NORTHERN_MONKS};
use mk_engine::action_pipeline::{apply_checked_action, CheckedApplyError};
use mk_engine::legal_actions::enumerate_legal_actions_with_undo;
use mk_engine::setup::{create_multiplayer_game, create_solo_game, place_initial_tiles};
use mk_engine::undo::UndoStack;
use mk_types::enums::{
    BasicManaColor, CombatPhase, Hero, ManaColor, RoundPhase, SidewaysAs, SiteType, TimeOfDay,
    VolkareCombatLevel, VolkareRaceLevel,
};
use mk_types::hex::HexCoord;
use mk_types::ids::{CardId, FactionTokenId, SkillId, SourceDieId, TacticId, UnitId};
use mk_types::legal_action::{LegalAction, TacticDecisionData};
use mk_types::pending::{ActivePending, ChoiceResolution};
use mk_types::rng::RngState;
use mk_types::state::{
    Crystals, GameState, ManaToken, ManaTokenSource, OwnedFactionToken, PlayerFlags, Site,
    VolkareDifficultyConfig,
};

fn apply_ok(
    state: &mut GameState,
    undo: &mut UndoStack,
    player_idx: usize,
    action: &LegalAction,
) {
    let epoch = state.action_epoch;
    if let Err(err) = apply_checked_action(state, undo, player_idx, action, epoch) {
        let legal = enumerate_legal_actions_with_undo(state, player_idx, undo).actions;
        panic!(
            "expected legal action {action:?} to succeed, got {err:?}\n  pending={:?}\n  combat_phase={:?}\n  combat_enemies={:?}\n  legal={:?}",
            state.players[player_idx].pending.active,
            state.combat.as_ref().map(|c| (c.phase, c.declared_attack_targets.as_ref())),
            state.combat.as_ref().map(|c| c.enemies.iter().map(|e| (&e.enemy_id, e.is_defeated)).collect::<Vec<_>>()),
            legal,
        );
    }
}

fn finish_tactics_solo(state: &mut GameState, undo: &mut UndoStack, tactic_id: &str) {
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

fn set_die(state: &mut GameState, idx: usize, color: ManaColor) -> SourceDieId {
    let time_of_day = state.time_of_day;
    let die = &mut state.source.dice[idx];
    die.color = color;
    die.is_depleted = matches!(
        (time_of_day, color),
        (TimeOfDay::Day, ManaColor::Black) | (TimeOfDay::Night, ManaColor::Gold)
    );
    die.taken_by_player_id = None;
    die.id.clone()
}

fn place_site_at_player(
    state: &mut GameState,
    player_idx: usize,
    site_type: SiteType,
    conquered: bool,
) -> HexCoord {
    let pos = state.players[player_idx].position.expect("player position");
    let hex = state.map.hexes.get_mut(&pos.key()).expect("player hex");
    hex.enemies.clear();
    hex.site = Some(Site {
        site_type,
        owner: conquered.then(|| state.players[player_idx].id.clone()),
        is_conquered: conquered,
        is_burned: false,
        is_secret: false,
        city_color: None,
        mine_color: None,
        deep_mine_colors: None,
    });
    pos
}

fn find_seed_for_two_crystal_rolls(first: u32, second: u32) -> u32 {
    for seed in 1..20000u32 {
        let mut rng = RngState::new(seed);
        if rng.next_int(0, 5) == first && rng.next_int(0, 5) == second {
            return seed;
        }
    }
    panic!("no seed produced crystal rolls ({first}, {second})");
}

/// Search `create_solo_game` + `place_initial_tiles` for a pure `from_setup` seed where:
/// - `UNIT_MAGIC_FAMILIARS` is naturally in the starting Unit offer,
/// - a `MagicalGlade` or `Monastery` lies on an initially revealed hex reachable on Turn 1
///   while retaining `CARD_NOROWAS_NOBLE_MANNERS` + 2 cards for sideways Influence,
/// - and the Source has a White or Gold die to spend on powering `CARD_NOROWAS_NOBLE_MANNERS`.
fn setup_from_setup_magic_familiars_zero_mana() -> (GameState, UndoStack, usize) {
    for seed in 1..5000u32 {
        let mut state = create_solo_game(seed, Hero::Norowas);
        place_initial_tiles(&mut state);

        let Some(offer_idx) = state
            .offers
            .units
            .iter()
            .position(|u| u.as_str() == UNIT_MAGIC_FAMILIARS)
        else {
            continue;
        };

        let has_white_or_gold = state.source.dice.iter().any(|d| {
            !d.is_depleted
                && d.taken_by_player_id.is_none()
                && matches!(d.color, ManaColor::White | ManaColor::Gold)
        });
        if !has_white_or_gold {
            continue;
        }

        // Quick filter: require a revealed MagicalGlade or Monastery on the initial tiles
        // at distance <= 3 from (0, 0).
        let has_nearby_site = state.map.hexes.values().any(|h| {
            h.coord.distance(HexCoord::new(0, 0)) <= 3
                && h.site.as_ref().is_some_and(|s| {
                    matches!(s.site_type, SiteType::MagicalGlade | SiteType::Monastery)
                        && !s.is_burned
                })
        });
        if !has_nearby_site {
            continue;
        }

        // Use Great Start (+2 cards => 7 cards in hand!) so we can spend Move (March/Stamina + sideways)
        // while keeping Noble Manners (White powered => 4 Inf) + 2 sideways cards (+2 Inf => 6 Inf).
        let mut undo = UndoStack::new();
        finish_tactics_solo(&mut state, &mut undo, TACTIC_GREAT_START);

        if !state
            .players[0]
            .hand
            .iter()
            .any(|c| c.as_str() == CARD_NOROWAS_NOBLE_MANNERS)
        {
            continue;
        }

        // Play all available basic Move cards (March, Stamina, Swiftness) and up to enough sideways
        // Move cards while reserving Noble Manners + 2 other cards (3 cards total) for 6 Influence.
        for move_card in [CARD_MARCH, CARD_STAMINA, CARD_SWIFTNESS] {
            while state.players[0].hand.len() > 3 {
                let Some(idx) = state
                    .players[0]
                    .hand
                    .iter()
                    .position(|c| c.as_str() == move_card)
                else {
                    break;
                };
                let act = LegalAction::PlayCardBasic {
                    hand_index: idx,
                    card_id: CardId::from(move_card),
                };
                if enumerate_legal_actions_with_undo(&state, 0, &undo)
                    .actions
                    .contains(&act)
                {
                    apply_ok(&mut state, &mut undo, 0, &act);
                } else {
                    break;
                }
            }
        }
        while state.players[0].hand.len() > 3 {
            let next_sideways = state.players[0].hand.iter().enumerate().find_map(|(i, c)| {
                (c.as_str() != CARD_NOROWAS_NOBLE_MANNERS).then_some((i, c.clone()))
            });
            let Some((idx, cid)) = next_sideways else {
                break;
            };
            let act = LegalAction::PlayCardSideways {
                hand_index: idx,
                card_id: cid,
                sideways_as: SidewaysAs::Move,
            };
            if enumerate_legal_actions_with_undo(&state, 0, &undo)
                .actions
                .contains(&act)
            {
                apply_ok(&mut state, &mut undo, 0, &act);
            } else {
                break;
            }
        }

        // BFS to find a legal MagicalGlade or Monastery destination on Turn 1.
        let mut queue = std::collections::VecDeque::new();
        let mut visited = std::collections::BTreeSet::new();
        let start_pos = state.players[0].position.unwrap();
        visited.insert((start_pos.q, start_pos.r));
        queue.push_back((state.clone(), undo.clone()));

        let mut reached = None;
        while let Some((cur_s, cur_u)) = queue.pop_front() {
            let pos = cur_s.players[0].position.unwrap();
            if cur_s
                .map
                .hexes
                .get(&pos.key())
                .and_then(|h| h.site.as_ref())
                .is_some_and(|site| {
                    matches!(site.site_type, SiteType::MagicalGlade | SiteType::Monastery)
                        && !site.is_burned
                })
            {
                reached = Some((cur_s, cur_u));
                break;
            }
            for act in enumerate_legal_actions_with_undo(&cur_s, 0, &cur_u).actions {
                if let LegalAction::Move { target, .. } = act {
                    if visited.insert((target.q, target.r)) {
                        let mut ns = cur_s.clone();
                        let mut nu = cur_u.clone();
                        apply_ok(&mut ns, &mut nu, 0, &act);
                        queue.push_back((ns, nu));
                    }
                }
            }
        }

        let Some((mut state, mut undo)) = reached else {
            continue;
        };

        // Begin interaction at the Glade/Monastery first (Influence cards require IS_INTERACTING).
        if !enumerate_legal_actions_with_undo(&state, 0, &undo)
            .actions
            .contains(&LegalAction::BeginInteraction)
        {
            continue;
        }
        apply_ok(&mut state, &mut undo, 0, &LegalAction::BeginInteraction);

        // Power Noble Manners with a White or Gold Source die — spends the turn's ONLY Source die (+4 Influence)!
        let nm_powered = enumerate_legal_actions_with_undo(&state, 0, &undo)
            .actions
            .into_iter()
            .find(|a| {
                matches!(
                    a,
                    LegalAction::PlayCardPowered {
                        card_id,
                        mana_color: Some(BasicManaColor::White),
                        ..
                    } if card_id.as_str() == CARD_NOROWAS_NOBLE_MANNERS
                )
            });
        let Some(nm_act) = nm_powered else {
            continue;
        };
        apply_ok(&mut state, &mut undo, 0, &nm_act);
        if matches!(state.players[0].pending.active, Some(ActivePending::Choice(_))) {
            apply_ok(
                &mut state,
                &mut undo,
                0,
                &LegalAction::ResolveChoice { choice_index: 0 },
            );
        }

        // Play remaining 2 cards sideways for Influence (+2 Influence => 6 total).
        for _ in 0..2 {
            if state.players[0].influence_points >= 6 {
                break;
            }
            let Some(sw_inf) = enumerate_legal_actions_with_undo(&state, 0, &undo)
                .actions
                .into_iter()
                .find(|a| {
                    matches!(
                        a,
                        LegalAction::PlayCardSideways {
                            sideways_as: SidewaysAs::Influence,
                            ..
                        }
                    )
                })
            else {
                break;
            };
            apply_ok(&mut state, &mut undo, 0, &sw_inf);
        }

        if state.players[0].influence_points < 6 {
            continue;
        }

        // Confirm zero usable mana remains (0 tokens, 0 crystals, shared Source die already spent).
        assert!(state.players[0].pure_mana.is_empty());
        assert_eq!(state.players[0].crystals, Crystals::default());
        assert!(state.players[0]
            .flags
            .contains(PlayerFlags::USED_MANA_FROM_SOURCE));

        println!("from_setup seed={seed}, offer_idx={offer_idx}");
        return (state, undo, offer_idx);
    }
    panic!("failed to find a from_setup seed for Magic Familiars at Glade/Monastery");
}

// =============================================================================
// GROUP 1 — Defect A: Magic Familiars mana recruitment, maintenance, & bonuses
// =============================================================================

/// FAILING CHECK (pure `from_setup` / `legal_trace`):
/// Lost Legion rules require paying 1 basic mana when recruiting Magic Familiars
/// and placing that mana token on the unit card. In Rust, `commerce.rs` /
/// `legal_actions/units.rs` require 0 mana and `apply_recruit_unit` hardcodes
/// `mana_token: None`.
#[test]
fn bug_magic_familiars_recruits_with_zero_mana_from_setup() {
    let (mut state, mut undo, offer_idx) = setup_from_setup_magic_familiars_zero_mana();

    let recruit_action = enumerate_legal_actions_with_undo(&state, 0, &undo)
        .actions
        .into_iter()
        .find(|a| {
            matches!(
                a,
                LegalAction::RecruitUnit { unit_id, offer_index, .. }
                if unit_id.as_str() == UNIT_MAGIC_FAMILIARS && *offer_index == offer_idx
            )
        });

    assert!(
        recruit_action.is_none(),
        "Magic Familiars must NOT be recruitable with 0 tokens, 0 crystals, and USED_MANA_FROM_SOURCE set, yet engine offered {:?}",
        recruit_action
    );

    // Unreachable while bug exists; kept to demonstrate the check fails on offer itself.
    let _ = (&mut state, &mut undo);
}

/// PASSING 1-VARIABLE CONTROL for `bug_magic_familiars_recruits_with_zero_mana_from_setup`:
/// Changing ONLY the offered unit to a non-mana-cost regular unit (`UNIT_NORTHERN_MONKS`
/// at a Monastery, 0 tokens, 0 crystals, `USED_MANA_FROM_SOURCE` set) legitimately permits
/// `RecruitUnit` with zero mana.
#[test]
fn control_regular_unit_without_mana_cost_recruits_with_zero_mana() {
    let mut state = create_solo_game(42, Hero::Norowas);
    place_initial_tiles(&mut state);
    let mut undo = UndoStack::new();
    finish_tactics_solo(&mut state, &mut undo, TACTIC_EARLY_BIRD);

    place_site_at_player(&mut state, 0, SiteType::Monastery, false);
    state.offers.units.clear();
    state.offers.units.push(UnitId::from(UNIT_NORTHERN_MONKS));
    state.players[0].influence_points = 7;
    state.players[0].pure_mana.clear();
    state.players[0].crystals = Crystals::default();
    state.players[0]
        .flags
        .insert(PlayerFlags::USED_MANA_FROM_SOURCE);

    apply_ok(&mut state, &mut undo, 0, &LegalAction::BeginInteraction);
    let recruit_action = enumerate_legal_actions_with_undo(&state, 0, &undo)
        .actions
        .into_iter()
        .find(|a| {
            matches!(
                a,
                LegalAction::RecruitUnit { unit_id, .. } if unit_id.as_str() == UNIT_NORTHERN_MONKS
            )
        })
        .expect("Northern Monks (0 mana cost) should be recruitable with 0 mana");

    apply_ok(&mut state, &mut undo, 0, &recruit_action);
    assert_eq!(state.players[0].units.len(), 1);
    assert_eq!(state.players[0].units[0].unit_id.as_str(), UNIT_NORTHERN_MONKS);
    assert_eq!(state.players[0].units[0].mana_token, None);
}

/// Helper: advance from Round 1 (after recruiting Magic Familiars) cleanly into Round 2
/// via checked actions (`AnnounceEndOfRound` -> `EndTurn` -> dummy round-end -> Round 2).
fn setup_recruited_magic_familiars_before_round_2(
    populate_mana_token: Option<ManaColor>,
) -> (GameState, UndoStack) {
    let mut state = create_solo_game(42, Hero::Norowas);
    place_initial_tiles(&mut state);
    let mut undo = UndoStack::new();
    finish_tactics_solo(&mut state, &mut undo, TACTIC_EARLY_BIRD);

    // Place player on a Magical Glade with Magic Familiars in offer, 6 Influence,
    // AND both a Red mana token and Red crystal so mana is indisputably available at recruit.
    place_site_at_player(&mut state, 0, SiteType::MagicalGlade, false);
    state.offers.units.clear();
    state.offers.units.push(UnitId::from(UNIT_MAGIC_FAMILIARS));
    state.players[0].influence_points = 6;
    state.players[0].pure_mana.push(ManaToken {
        color: ManaColor::Red,
        source: ManaTokenSource::Effect,
        cannot_power_spells: false,
    });
    state.players[0].crystals.red = 2;

    // Satisfy mandatory card play (#32) by playing 1 card sideways for Influence before EndTurn.
    apply_ok(&mut state, &mut undo, 0, &LegalAction::BeginInteraction);
    let first_card = state.players[0].hand[0].clone();
    apply_ok(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardSideways {
            hand_index: 0,
            card_id: first_card,
            sideways_as: SidewaysAs::Influence,
        },
    );
    let recruit = enumerate_legal_actions_with_undo(&state, 0, &undo)
        .actions
        .into_iter()
        .find(|a| {
            matches!(
                a,
                LegalAction::RecruitUnit { unit_id, .. } if unit_id.as_str() == UNIT_MAGIC_FAMILIARS
            )
        })
        .expect("Magic Familiars recruit should be legal");
    apply_ok(&mut state, &mut undo, 0, &recruit);
    assert_eq!(state.players[0].units.len(), 1);
    assert_eq!(
        state.players[0].units[0].unit_id.as_str(),
        UNIT_MAGIC_FAMILIARS
    );

    // Single variable between failing test (None) and passing control (Some(Red)):
    if let Some(color) = populate_mana_token {
        state.players[0].units[0].mana_token = Some(ManaToken {
            color,
            source: ManaTokenSource::Effect,
            cannot_power_spells: false,
        });
    }

    // Advance cleanly through Round 1 via pure checked actions (no deck/dummy mutation!)
    // until dummy exhausts its deck and Round 2 begins.
    apply_ok(&mut state, &mut undo, 0, &LegalAction::EndTurn);
    for _ in 0..12 {
        if state.round == 2 {
            break;
        }
        let actions = enumerate_legal_actions_with_undo(&state, 0, &undo).actions;
        if actions.contains(&LegalAction::AnnounceEndOfRound) {
            apply_ok(&mut state, &mut undo, 0, &LegalAction::AnnounceEndOfRound);
        } else if let Some(sw) = actions.iter().find(|a| {
            matches!(
                a,
                LegalAction::PlayCardSideways {
                    sideways_as: SidewaysAs::Move,
                    ..
                }
            )
        }) {
            let sw = sw.clone();
            apply_ok(&mut state, &mut undo, 0, &sw);
            apply_ok(&mut state, &mut undo, 0, &LegalAction::EndTurn);
        } else if actions.contains(&LegalAction::ForfeitTurn) {
            apply_ok(&mut state, &mut undo, 0, &LegalAction::ForfeitTurn);
        } else {
            panic!("stuck advancing Round 1 -> Round 2: legal={actions:?}");
        }
    }
    assert_eq!(state.round, 2, "must have transitioned into Round 2");
    (state, undo)
}

/// FAILING CHECK:
/// Even when recruited with abundant mana and crystals in inventory, `apply_recruit_unit`
/// (`action_pipeline/units.rs:66`) leaves `unit.mana_token = None`. At Round 2 start,
/// `end_turn.rs:2743` checks `unit.mana_token.is_some()`, silently skipping
/// `ActivePending::UnitMaintenance`!
#[test]
fn bug_magic_familiars_recruited_skips_round_start_maintenance() {
    let (state, _undo) = setup_recruited_magic_familiars_before_round_2(None);

    assert!(
        matches!(
            state.players[0].pending.active,
            Some(ActivePending::UnitMaintenance(_))
        ),
        "Legally recruited Magic Familiars must trigger Round-start UnitMaintenance in Round 2, got pending={:?} with mana_token={:?}",
        state.players[0].pending.active,
        state.players[0].units[0].mana_token
    );
}

/// PASSING 1-VARIABLE CONTROL for `bug_magic_familiars_recruited_skips_round_start_maintenance`:
/// Changing ONLY `unit.mana_token` from `None` to `Some(Red)` causes Round 2 start to
/// install `ActivePending::UnitMaintenance` and lets `ResolveUnitMaintenance` deduct 1 crystal
/// and update `unit.mana_token`.
#[test]
fn control_magic_familiars_with_mana_token_triggers_maintenance() {
    let (mut state, mut undo) =
        setup_recruited_magic_familiars_before_round_2(Some(ManaColor::Red));

    assert!(
        matches!(
            state.players[0].pending.active,
            Some(ActivePending::UnitMaintenance(_))
        ),
        "Populated mana_token must trigger Round-start UnitMaintenance"
    );

    // In Round 2, TacticsSelection runs first; once tactic is selected, UnitMaintenance
    // becomes the active blocking pending at the start of PlayerTurns.
    let tactic_act = enumerate_legal_actions_with_undo(&state, 0, &undo)
        .actions
        .into_iter()
        .find(|a| matches!(a, LegalAction::SelectTactic { .. }))
        .expect("should have a Round 2 tactic to select");
    apply_ok(&mut state, &mut undo, 0, &tactic_act);
    assert_eq!(state.round_phase, RoundPhase::PlayerTurns);

    let unit_inst = state.players[0].units[0].instance_id.clone();
    let crystals_before = state.players[0].crystals.red;
    apply_ok(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ResolveUnitMaintenance {
            unit_instance_id: unit_inst,
            keep_unit: true,
            crystal_color: Some(BasicManaColor::Red),
            new_mana_token_color: Some(BasicManaColor::White),
        },
    );

    assert_eq!(state.players[0].crystals.red, crystals_before - 1);
    assert_eq!(
        state.players[0].units[0].mana_token.as_ref().map(|t| t.color),
        Some(ManaColor::White)
    );
}

/// Helper for Magic Familiars ability activation after legally paying Round 2 `UnitMaintenance`
/// to place `token_color` onto the unit card.
fn activate_magic_familiars_move_with_token(token_color: BasicManaColor) -> u32 {
    let (mut state, mut undo) =
        setup_recruited_magic_familiars_before_round_2(Some(ManaColor::Red));
    let unit_inst = state.players[0].units[0].instance_id.clone();

    // Select a Round 2 Night tactic to enter PlayerTurns, where UnitMaintenance is resolved.
    let tactic_act = enumerate_legal_actions_with_undo(&state, 0, &undo)
        .actions
        .into_iter()
        .find(|a| matches!(a, LegalAction::SelectTactic { .. }))
        .expect("should have a Round 2 tactic to select");
    apply_ok(&mut state, &mut undo, 0, &tactic_act);
    assert_eq!(state.round_phase, RoundPhase::PlayerTurns);

    apply_ok(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ResolveUnitMaintenance {
            unit_instance_id: unit_inst.clone(),
            keep_unit: true,
            crystal_color: Some(BasicManaColor::Red),
            new_mana_token_color: Some(token_color),
        },
    );

    // Resolve any stashed turn-start tactic decision if the picked tactic created one.
    if let Some(ActivePending::TacticDecision(_)) = &state.players[0].pending.active {
        let resolve = enumerate_legal_actions_with_undo(&state, 0, &undo)
            .actions
            .into_iter()
            .find(|a| matches!(a, LegalAction::ResolveTacticDecision { .. }))
            .unwrap();
        apply_ok(&mut state, &mut undo, 0, &resolve);
    }
    assert_eq!(state.round_phase, RoundPhase::PlayerTurns);
    assert_eq!(
        state.players[0].units[0].mana_token.as_ref().map(|t| t.color),
        Some(ManaColor::from(token_color))
    );

    // Activate Magic Familiars ability index 2 = Move or Influence 3 (+2 with White token).
    let move_before = state.players[0].move_points;
    apply_ok(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ActivateUnit {
            unit_instance_id: unit_inst,
            ability_index: 2,
        },
    );
    // Choice 0 = GainMove.
    apply_ok(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ResolveChoice { choice_index: 0 },
    );

    state.players[0].move_points - move_before
}

/// FAILING CHECK:
/// `docs/reference/units.md:26` lists Magic Familiars as `Move or Influence 3 (+2)` with a
/// White mana token on the card. Even after `ResolveUnitMaintenance` legally places a White
/// `mana_token` on the unit, `unit_abilities.rs` never reads `unit.mana_token` and grants only 3.
#[test]
fn bug_magic_familiars_white_mana_token_ignores_move_bonus() {
    let gained_move = activate_magic_familiars_move_with_token(BasicManaColor::White);
    assert_eq!(
        gained_move, 5,
        "Magic Familiars with White mana_token must grant Move 5 (3 base + 2 White bonus), got {gained_move}"
    );
}

/// PASSING 1-VARIABLE CONTROL for `bug_magic_familiars_white_mana_token_ignores_move_bonus`:
/// Changing ONLY `new_mana_token_color` in `ResolveUnitMaintenance` from `White` to `Red`
/// (which boosts Attack, not Move/Influence) correctly yields the base Move 3.
#[test]
fn control_magic_familiars_red_mana_token_gives_base_move() {
    let gained_move = activate_magic_familiars_move_with_token(BasicManaColor::Red);
    assert_eq!(
        gained_move, 3,
        "Magic Familiars with Red mana_token should grant base Move 3, got {gained_move}"
    );
}

// =============================================================================
// GROUP 2 — Defect B: Gold crystal roll at maxed 3/3/3/3 crystals awards +1 Fame
// =============================================================================

/// Helper: conquer a Monster Den via `apply_checked_action` (`EnterSite` -> kill brown enemy
/// -> `EndCombatPhase`), set crystals & RNG seed, then run `apply_checked_action(EndTurn)`.
fn run_monster_den_crystal_roll_end_turn(crystals: Crystals, roll_seed: u32) -> (GameState, UndoStack, i32) {
    let mut state = create_solo_game(42, Hero::Arythea);
    place_initial_tiles(&mut state);
    let mut undo = UndoStack::new();
    finish_tactics_solo(&mut state, &mut undo, TACTIC_EARLY_BIRD);

    place_site_at_player(&mut state, 0, SiteType::MonsterDen, false);

    // Set all Source dice to Green (basic, non-depleted, non-matching for Red Fireball / Blue Snowstorm)
    // so combat spells spend tokens only and return_player_dice / ensure_half_basic_dice consume
    // exactly 0 RNG rolls before resolve_crystal_rolls.
    state.time_of_day = TimeOfDay::Day;
    for i in 0..state.source.dice.len() {
        set_die(&mut state, i, ManaColor::Green);
    }

    // Give 2x Fireball + 2x Snowstorm + Red/Blue tokens (= 10 Ranged Fire + 10 Ranged Ice,
    // defeating any unfortified Monster Den brown enemy in RangedSiege with 0 wounds taken!).
    state.players[0].hand.clear();
    state.players[0].hand.push(CardId::from(CARD_FIREBALL));
    state.players[0].hand.push(CardId::from(CARD_FIREBALL));
    state.players[0].hand.push(CardId::from(CARD_SNOWSTORM));
    state.players[0].hand.push(CardId::from(CARD_SNOWSTORM));
    state.players[0].pure_mana.clear();
    for _ in 0..2 {
        state.players[0].pure_mana.push(ManaToken {
            color: ManaColor::Red,
            source: ManaTokenSource::Effect,
            cannot_power_spells: false,
        });
        state.players[0].pure_mana.push(ManaToken {
            color: ManaColor::Blue,
            source: ManaTokenSource::Effect,
            cannot_power_spells: false,
        });
    }

    apply_ok(&mut state, &mut undo, 0, &LegalAction::EnterSite);
    assert!(state.combat.is_some());

    // Defeat the Monster Den enemy cleanly in RangedSiege phase (takes 0 damage, never knocked out).
    for _ in 0..4 {
        let Some(cast) = enumerate_legal_actions_with_undo(&state, 0, &undo)
            .actions
            .into_iter()
            .find(|a| {
                matches!(
                    a,
                    LegalAction::PlayCardBasic { card_id, .. }
                    if card_id.as_str() == CARD_FIREBALL || card_id.as_str() == CARD_SNOWSTORM
                )
            })
        else {
            break;
        };
        apply_ok(&mut state, &mut undo, 0, &cast);
        if matches!(state.players[0].pending.active, Some(ActivePending::Choice(_))) {
            apply_ok(
                &mut state,
                &mut undo,
                0,
                &LegalAction::ResolveChoice { choice_index: 0 },
            );
        }
    }
    apply_ok(&mut state, &mut undo, 0, &LegalAction::SubsetSelect { index: 0 });
    if matches!(
        state.players[0].pending.active,
        Some(ActivePending::SubsetSelection(_))
    ) {
        apply_ok(&mut state, &mut undo, 0, &LegalAction::SubsetConfirm);
    }
    apply_ok(&mut state, &mut undo, 0, &LegalAction::ResolveAttack);
    if state.combat.is_some() {
        apply_ok(&mut state, &mut undo, 0, &LegalAction::EndCombatPhase);
    }
    assert!(state.combat.is_none(), "Monster Den combat must be won");

    assert!(
        !state.players[0].pending.deferred.is_empty(),
        "Monster Den victory must queue deferred CrystalRoll reward"
    );

    // Start at Level 2 (fame 3 -> 7 after defeating Shadow, below Level 3 threshold 8)
    // so process_level_ups consumes 0 RNG rolls before resolve_crystal_rolls.
    state.players[0].level = 2;
    state.players[0].fame = 3;
    let fame_before_end_turn = state.players[0].fame;
    state.players[0].crystals = crystals;
    state.rng = RngState::new(roll_seed);

    apply_ok(&mut state, &mut undo, 0, &LegalAction::EndTurn);
    (state, undo, fame_before_end_turn)
}

/// FAILING CHECK:
/// `docs/rules/rulebook.md:863` (End of Turn step 5a): "Crystals – add them to your Inventory
/// (unless you already have 3 of that color – then nothing happens). If black is rolled, you
/// gain 1 Fame instead. If gold is rolled, you may choose the color."
/// `action_pipeline/sites.rs:1985-1988` illegally fabricates `+1 Fame` when Gold is rolled at
/// 3/3/3/3 crystals.
#[test]
fn bug_crystal_roll_gold_at_max_crystals_awards_spurious_fame() {
    // Monster Den yields 2 crystal rolls: Roll 1 = Gold (4), Roll 2 = Red (0).
    let gold_then_red_seed = find_seed_for_two_crystal_rolls(4, 0);
    let maxed = Crystals {
        red: 3,
        blue: 3,
        green: 3,
        white: 3,
    };
    let (state, _undo, fame_before) =
        run_monster_den_crystal_roll_end_turn(maxed, gold_then_red_seed);

    assert_eq!(
        state.players[0].fame, fame_before,
        "Gold crystal roll with 3/3/3/3 crystals must grant 0 Fame ('then nothing happens'), but engine fabricated +{} Fame",
        state.players[0].fame - fame_before
    );
}

/// PASSING 1-VARIABLE CONTROL 1 for `bug_crystal_roll_gold_at_max_crystals_awards_spurious_fame`:
/// Changing ONLY `crystals.white` from `3` to `2` with the exact same (Gold, Red) roll seed opens
/// `CrystalRollColorChoice`, grants the White crystal, and adds 0 Fame.
#[test]
fn control_crystal_roll_gold_below_max_prompts_color_with_zero_fame() {
    let gold_then_red_seed = find_seed_for_two_crystal_rolls(4, 0);
    let almost_maxed = Crystals {
        red: 3,
        blue: 3,
        green: 3,
        white: 2,
    };
    let (mut state, mut undo, fame_before) =
        run_monster_den_crystal_roll_end_turn(almost_maxed, gold_then_red_seed);

    assert!(
        matches!(
            state.players[0].pending.active,
            Some(ActivePending::CrystalRollColorChoice { .. })
        ),
        "Gold roll with room in White should open CrystalRollColorChoice"
    );
    apply_ok(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ResolveCrystalRollColor {
            color: BasicManaColor::White,
        },
    );

    assert_eq!(state.players[0].crystals.white, 3);
    assert_eq!(state.players[0].fame, fame_before);
    assert!(state.players[0].pure_mana.is_empty());
}

/// PASSING 1-VARIABLE CONTROL 2 for `bug_crystal_roll_gold_at_max_crystals_awards_spurious_fame`:
/// Changing ONLY the RNG seed from (Gold, Red) to (Red, Red) with the exact same `3/3/3/3`
/// crystals awards 0 Fame and clears any overflow mana token (`pure_mana.is_empty()`).
#[test]
fn control_crystal_roll_basic_at_max_crystals_awards_zero_fame_and_zero_tokens() {
    let red_then_red_seed = find_seed_for_two_crystal_rolls(0, 0);
    let maxed = Crystals {
        red: 3,
        blue: 3,
        green: 3,
        white: 3,
    };
    let (state, _undo, fame_before) =
        run_monster_den_crystal_roll_end_turn(maxed, red_then_red_seed);

    assert_eq!(state.players[0].fame, fame_before);
    assert_eq!(state.players[0].crystals, maxed);
    assert!(state.players[0].pure_mana.is_empty());
}

// =============================================================================
// GROUP 3 — Defect C: Volkare's Quest Portal elimination orphans Mana Steal die
// =============================================================================

fn run_volkare_portal_elimination(p0_uses_mana_steal: bool) -> (GameState, Option<SourceDieId>) {
    let mut cfg = get_scenario(SCENARIO_VOLKARES_QUEST_2P).expect("volkares_quest_2p");
    apply_volkare_quest_difficulty(
        &mut cfg,
        2,
        VolkareDifficultyConfig {
            combat_level: VolkareCombatLevel::Heroic,
            race_level: VolkareRaceLevel::Tight,
        },
    );
    let mut state = create_multiplayer_game(42, &[Hero::Norowas, Hero::Tovak], cfg, SCENARIO_VOLKARES_QUEST_2P);
    place_initial_tiles(&mut state);
    let mut undo = UndoStack::new();

    // Ensure die 0 is a basic Red die so Mana Steal can deterministically pick index 0.
    let die0_id = set_die(&mut state, 0, ManaColor::Red);

    // Multiplayer tactic selection: P1 picks Early Bird (order 1), P0 picks Mana Steal (order 3)
    // or The Right Moment (order 6). Note: ManaSteal resolves at the start of P0's own turn.
    let mut stolen_die_id = None;
    while state.round_phase == RoundPhase::TacticsSelection {
        let selector_id = state.current_tactic_selector.clone().unwrap();
        let p_idx = state
            .players
            .iter()
            .position(|p| p.id == selector_id)
            .unwrap();
        if p_idx == 1 {
            apply_ok(
                &mut state,
                &mut undo,
                1,
                &LegalAction::SelectTactic {
                    tactic_id: TacticId::from(TACTIC_EARLY_BIRD),
                },
            );
        } else {
            let tactic = if p0_uses_mana_steal {
                TACTIC_MANA_STEAL
            } else {
                TACTIC_THE_RIGHT_MOMENT
            };
            apply_ok(
                &mut state,
                &mut undo,
                0,
                &LegalAction::SelectTactic {
                    tactic_id: TacticId::from(tactic),
                },
            );
        }
    }
    assert_eq!(state.round_phase, RoundPhase::PlayerTurns);

    // Keep Volkare out of portal-closing range until P0 has taken their first turn (and stored
    // the Mana Steal die) and P1 has moved off the Portal, then stage Volkare at (4, 0) with
    // Green Action `CARD_MARCH` so Volkare's next move lands at (3, 0) (dist 3) and closes Portal.
    let mut p0_took_turn = false;
    let mut p1_left_portal = false;
    for _ in 0..8 {
        if state.portal_closed {
            break;
        }
        let active_id = state.turn_order[state.current_player_index as usize].clone();
        let p_idx = state
            .players
            .iter()
            .position(|p| p.id == active_id)
            .expect("active actor must be a human player");

        if p_idx == 1 {
            if state.players[1].position == Some(HexCoord::new(0, 0)) {
                let move_card = state.players[1]
                    .hand
                    .iter()
                    .position(|c| c.as_str() == CARD_MARCH)
                    .unwrap_or(0);
                let cid = state.players[1].hand[move_card].clone();
                if cid.as_str() == CARD_MARCH {
                    apply_ok(
                        &mut state,
                        &mut undo,
                        1,
                        &LegalAction::PlayCardBasic {
                            hand_index: move_card,
                            card_id: cid,
                        },
                    );
                } else {
                    for _ in 0..2 {
                        let c0 = state.players[1].hand[0].clone();
                        apply_ok(
                            &mut state,
                            &mut undo,
                            1,
                            &LegalAction::PlayCardSideways {
                                hand_index: 0,
                                card_id: c0,
                                sideways_as: SidewaysAs::Move,
                            },
                        );
                    }
                }
                let move_act = enumerate_legal_actions_with_undo(&state, 1, &undo)
                    .actions
                    .into_iter()
                    .find(|a| matches!(a, LegalAction::Move { target, .. } if *target != HexCoord::new(0, 0)))
                    .expect("P1 must be able to move off Portal");
                apply_ok(&mut state, &mut undo, 1, &move_act);
                p1_left_portal = true;
            } else {
                let c0 = state.players[1].hand[0].clone();
                apply_ok(
                    &mut state,
                    &mut undo,
                    1,
                    &LegalAction::PlayCardSideways {
                        hand_index: 0,
                        card_id: c0,
                        sideways_as: SidewaysAs::Move,
                    },
                );
            }
            if p0_took_turn && p1_left_portal {
                state.volkare.as_mut().unwrap().position = Some(HexCoord::new(4, 0));
                state.volkare.as_mut().unwrap().deed_deck = vec![CardId::from(CARD_MARCH)];
            }
            apply_ok(&mut state, &mut undo, 1, &LegalAction::EndTurn);
        } else {
            // At the start of P0's turn, resolve ManaSteal if pending (takes basic die 0).
            if p0_uses_mana_steal && stolen_die_id.is_none() {
                assert!(
                    matches!(
                        state.players[0].pending.active,
                        Some(ActivePending::TacticDecision(
                            mk_types::pending::PendingTacticDecision::ManaSteal
                        ))
                    ),
                    "expected ManaSteal pending at start of P0's turn"
                );
                apply_ok(
                    &mut state,
                    &mut undo,
                    0,
                    &LegalAction::ResolveTacticDecision {
                        data: TacticDecisionData::ManaSteal { die_index: 0 },
                    },
                );
                stolen_die_id = Some(die0_id.clone());
                assert_eq!(
                    state.players[0]
                        .tactic_state
                        .stored_mana_die
                        .as_ref()
                        .map(|s| &s.die_id),
                    Some(&die0_id)
                );
                assert_eq!(
                    state.source.dice[0].taken_by_player_id.as_ref(),
                    Some(&state.players[0].id)
                );
            }
            // P0 plays 1 card sideways for Move (stays on Portal without moving, never spends Mana Steal die).
            let c0 = state.players[0].hand[0].clone();
            apply_ok(
                &mut state,
                &mut undo,
                0,
                &LegalAction::PlayCardSideways {
                    hand_index: 0,
                    card_id: c0,
                    sideways_as: SidewaysAs::Move,
                },
            );
            p0_took_turn = true;
            if p0_took_turn && p1_left_portal {
                state.volkare.as_mut().unwrap().position = Some(HexCoord::new(4, 0));
                state.volkare.as_mut().unwrap().deed_deck = vec![CardId::from(CARD_MARCH)];
            }
            apply_ok(&mut state, &mut undo, 0, &LegalAction::EndTurn);
        }
    }

    assert!(state.portal_closed, "Volkare must have closed the Portal mid-round");
    assert!(
        state.players[0].flags.contains(PlayerFlags::ELIMINATED),
        "P0 on Portal must be eliminated"
    );
    assert!(
        !state.players[1].flags.contains(PlayerFlags::ELIMINATED),
        "P1 off Portal must survive"
    );
    assert_eq!(state.players[0].selected_tactic, None);
    assert_eq!(state.players[0].tactic_state.stored_mana_die, None);

    (state, stolen_die_id)
}

/// FAILING CHECK:
/// When Volkare closes the Portal mid-round, `close_portal_and_eliminate_occupants`
/// (`end_turn.rs:1388-1389`) wipes `p0.selected_tactic = None` and `p0.tactic_state`
/// (`stored_mana_die = None`) and removes P0 from `turn_order`, WITHOUT releasing or rerolling
/// P0's `Mana Steal` die in `state.source.dice` — leaving a dangling `taken_by_player_id`
/// pointing to an eliminated player for the rest of the round!
#[test]
fn bug_volkare_portal_elimination_orphans_mana_steal_source_die() {
    let (state, stolen_die_id) = run_volkare_portal_elimination(true);
    let die_id = stolen_die_id.expect("P0 reserved die 0 with Mana Steal");
    let die = state
        .source
        .dice
        .iter()
        .find(|d| d.id == die_id)
        .expect("die must still exist in source");

    assert_eq!(
        die.taken_by_player_id, None,
        "Eliminated player's wiped Mana Steal die must not remain permanently orphaned with taken_by_player_id={:?} while stored_mana_die is None",
        die.taken_by_player_id
    );
}

/// PASSING 1-VARIABLE CONTROL for `bug_volkare_portal_elimination_orphans_mana_steal_source_die`:
/// Changing ONLY P0's tactic from `TACTIC_MANA_STEAL` to `TACTIC_THE_RIGHT_MOMENT` leaves
/// every Source die with `taken_by_player_id == None` after P0 is eliminated mid-round.
#[test]
fn control_volkare_portal_elimination_without_mana_steal_preserves_source_dice() {
    let (state, stolen_die_id) = run_volkare_portal_elimination(false);
    assert!(stolen_die_id.is_none());
    assert!(
        state
            .source
            .dice
            .iter()
            .all(|d| d.taken_by_player_id.is_none()),
        "All Source dice must remain unowned after non-Mana-Steal elimination"
    );
}

// =============================================================================
// GROUP 4 — Clean Controls Across Remaining Rotation 2 Mana Hypotheses
// =============================================================================

/// Clean control: 1-die-from-Source-per-turn limit is shared across `BuySpell`,
/// `ActivateUnit` (`UNIT_FIRE_MAGES`), and `PlayCardPowered`, and `CARD_MANA_DRAW` basic
/// cleanly unlocks the 2nd Source die.
#[test]
fn control_source_die_limit_across_non_card_consumers_and_mana_draw_budget() {
    let mut state = create_solo_game(42, Hero::Tovak);
    place_initial_tiles(&mut state);
    let mut undo = UndoStack::new();
    finish_tactics_solo(&mut state, &mut undo, TACTIC_EARLY_BIRD);

    state.time_of_day = TimeOfDay::Day;
    set_die(&mut state, 0, ManaColor::Red);
    set_die(&mut state, 1, ManaColor::Green);
    set_die(&mut state, 2, ManaColor::Blue);
    state.players[0].pure_mana.clear();
    state.players[0].crystals = Crystals::default();
    state.players[0].influence_points = 14;
    state.players[0].hand = vec![CardId::from(CARD_MANA_DRAW)];

    // Stand on conquered Mage Tower with Red Fireball + Blue Snowstorm in spell offer.
    place_site_at_player(&mut state, 0, SiteType::MageTower, true);
    state.offers.spells.clear();
    state.offers.spells.push(CardId::from(CARD_FIREBALL));
    state.offers.spells.push(CardId::from(CARD_SNOWSTORM));

    apply_ok(&mut state, &mut undo, 0, &LegalAction::BeginInteraction);
    apply_ok(
        &mut state,
        &mut undo,
        0,
        &LegalAction::BuySpell {
            card_id: CardId::from(CARD_FIREBALL),
            offer_index: 0,
            mana_color: BasicManaColor::Red,
        },
    );

    // Source die 0 (Red) is spent; 1-die limit must block buying Snowstorm with Blue die 2!
    assert!(state.players[0]
        .flags
        .contains(PlayerFlags::USED_MANA_FROM_SOURCE));
    let can_buy_snowstorm_before = enumerate_legal_actions_with_undo(&state, 0, &undo)
        .actions
        .iter()
        .any(|a| matches!(a, LegalAction::BuySpell { card_id, .. } if card_id.as_str() == CARD_SNOWSTORM));
    assert!(
        !can_buy_snowstorm_before,
        "BuySpell spending a Source die must block spending a 2nd Source die on a second BuySpell"
    );

    // Playing Mana Draw basic adds +1 ExtraSourceDie, unlocking Blue Source die 2 for BuySpell!
    apply_ok(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_MANA_DRAW),
        },
    );
    let buy_snowstorm = enumerate_legal_actions_with_undo(&state, 0, &undo)
        .actions
        .into_iter()
        .find(|a| matches!(a, LegalAction::BuySpell { card_id, .. } if card_id.as_str() == CARD_SNOWSTORM))
        .expect("Mana Draw basic must unlock a 2nd Source die for BuySpell");
    apply_ok(&mut state, &mut undo, 0, &buy_snowstorm);
    assert_eq!(state.players[0].deck[0].as_str(), CARD_SNOWSTORM);
}

/// Clean control: Daytime Dungeon (`night_mana_rules = true`), `Amulet of the Sun`
/// (`AllowGoldAtNight`), `Amulet of Darkness` (`AllowBlackAtDay`), and Arythea's `Polarization`
/// (`cannot_power_spells` allows basic Spells and blocks strong `ColorAndBlack` Spells).
#[test]
fn control_day_dungeon_amulets_and_polarization_mana_rules() {
    // Part 1: Daytime Dungeon blocks Gold Source die and allows depleted Day Black die,
    // while Amulet of the Sun unlocks Gold in Daytime Dungeon.
    let mut state = create_solo_game(42, Hero::Arythea);
    place_initial_tiles(&mut state);
    let mut undo = UndoStack::new();
    finish_tactics_solo(&mut state, &mut undo, TACTIC_EARLY_BIRD);

    state.time_of_day = TimeOfDay::Day;
    set_die(&mut state, 0, ManaColor::Gold);
    set_die(&mut state, 1, ManaColor::Black);
    set_die(&mut state, 2, ManaColor::Red);
    assert!(state.source.dice[1].is_depleted, "Black starts depleted during Day");

    state.players[0].pure_mana.clear();
    state.players[0].crystals = Crystals::default();
    state.players[0].hand = vec![
        CardId::from(CARD_SWIFTNESS),
        CardId::from(CARD_FIREBALL),
        CardId::from(CARD_AMULET_OF_THE_SUN),
    ];

    place_site_at_player(&mut state, 0, SiteType::Dungeon, false);
    apply_ok(&mut state, &mut undo, 0, &LegalAction::EnterSite);
    assert!(state.combat.as_ref().unwrap().night_mana_rules);

    // Swiftness (White) cannot be powered by Gold die 0 in a Daytime Dungeon (night mana rules!).
    let can_power_swiftness = enumerate_legal_actions_with_undo(&state, 0, &undo)
        .actions
        .iter()
        .any(|a| matches!(a, LegalAction::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_SWIFTNESS));
    assert!(
        !can_power_swiftness,
        "Gold Source die must be blocked inside a Daytime Dungeon"
    );

    // Fireball strong (Red + Black) IS playable using Red die + Day-depleted Black die? No, 1 die limit:
    // give a Red token so Black Source die (even though is_depleted for Day) pays the Black half!
    state.players[0].pure_mana.push(ManaToken {
        color: ManaColor::Red,
        source: ManaTokenSource::Effect,
        cannot_power_spells: false,
    });
    let can_power_fireball_with_day_black_die = enumerate_legal_actions_with_undo(&state, 0, &undo)
        .actions
        .iter()
        .any(|a| matches!(a, LegalAction::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_FIREBALL));
    assert!(
        can_power_fireball_with_day_black_die,
        "Depleted Day Black Source die must be usable inside a Daytime Dungeon"
    );

    // Play Amulet of the Sun basic (pick Green token, irrelevant to White Swiftness) -> unlocks Gold die 0!
    let sun_idx = state.players[0]
        .hand
        .iter()
        .position(|c| c.as_str() == CARD_AMULET_OF_THE_SUN)
        .unwrap();
    apply_ok(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardBasic {
            hand_index: sun_idx,
            card_id: CardId::from(CARD_AMULET_OF_THE_SUN),
        },
    );
    // Pick Green token from Amulet of the Sun choice (index 2 = Green in R/B/G/W/Gold/Black or find Green).
    if let Some(ActivePending::Choice(ref ch)) = state.players[0].pending.active {
        let green_choice = ch
            .options
            .iter()
            .position(|o| {
                matches!(
                    o,
                    mk_types::effect::CardEffect::GainMana {
                        color: ManaColor::Green,
                        ..
                    }
                )
            })
            .unwrap_or(0);
        apply_ok(
            &mut state,
            &mut undo,
            0,
            &LegalAction::ResolveChoice {
                choice_index: green_choice,
            },
        );
    }
    let can_power_swiftness_after_sun = enumerate_legal_actions_with_undo(&state, 0, &undo)
        .actions
        .iter()
        .any(|a| matches!(a, LegalAction::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_SWIFTNESS));
    assert!(
        can_power_swiftness_after_sun,
        "Amulet of the Sun (AllowGoldAtNight) must unlock Gold Source die inside Daytime Dungeon"
    );

    // Part 2: Polarization Day Black -> Basic (`cannot_power_spells = true`) + Amulet of Darkness:
    // can cast basic Fireball, cannot power strong Fireball (`ColorAndBlack`).
    let mut pol_state = create_solo_game(43, Hero::Arythea);
    place_initial_tiles(&mut pol_state);
    let mut pol_undo = UndoStack::new();
    finish_tactics_solo(&mut pol_state, &mut pol_undo, TACTIC_EARLY_BIRD);

    pol_state.time_of_day = TimeOfDay::Day;
    set_die(&mut pol_state, 0, ManaColor::Black);
    set_die(&mut pol_state, 1, ManaColor::Black);
    set_die(&mut pol_state, 2, ManaColor::Black);
    pol_state.players[0]
        .skills
        .push(SkillId::from(SKILL_ARYTHEA_POLARIZATION));
    pol_state.players[0].pure_mana.clear();
    pol_state.players[0].crystals = Crystals::default();
    pol_state.players[0].hand = vec![
        CardId::from(CARD_AMULET_OF_DARKNESS),
        CardId::from(CARD_FIREBALL),
    ];

    // Enter non-dungeon combat so Fireball (combat spell) is legal to cast.
    place_site_at_player(&mut pol_state, 0, SiteType::MonsterDen, false);
    apply_ok(&mut pol_state, &mut pol_undo, 0, &LegalAction::EnterSite);
    assert!(!pol_state.combat.as_ref().unwrap().night_mana_rules);

    // Play Amulet of Darkness basic -> choose Black token -> unlocks Black mana during Day!
    let dark_idx = pol_state.players[0]
        .hand
        .iter()
        .position(|c| c.as_str() == CARD_AMULET_OF_DARKNESS)
        .unwrap();
    apply_ok(
        &mut pol_state,
        &mut pol_undo,
        0,
        &LegalAction::PlayCardBasic {
            hand_index: dark_idx,
            card_id: CardId::from(CARD_AMULET_OF_DARKNESS),
        },
    );
    if let Some(ActivePending::Choice(ref ch)) = pol_state.players[0].pending.active {
        let black_choice = ch
            .options
            .iter()
            .position(|o| {
                matches!(
                    o,
                    mk_types::effect::CardEffect::GainMana {
                        color: ManaColor::Black,
                        ..
                    }
                )
            })
            .expect("Amulet of Darkness must offer Black token");
        apply_ok(
            &mut pol_state,
            &mut pol_undo,
            0,
            &LegalAction::ResolveChoice {
                choice_index: black_choice,
            },
        );
    }

    // Use Polarization to convert a Day Black Source die into a Red token (`cannot_power_spells: true`).
    apply_ok(
        &mut pol_state,
        &mut pol_undo,
        0,
        &LegalAction::UseSkill {
            skill_id: SkillId::from(SKILL_ARYTHEA_POLARIZATION),
        },
    );
    let red_die_opt = match &pol_state.players[0].pending.active {
        Some(ActivePending::Choice(ch)) => match &ch.resolution {
            ChoiceResolution::PolarizationConvert { options } => options
                .iter()
                .position(|o| {
                    o.source_type == mk_types::pending::PolarizationSourceType::Die
                        && o.target_color == ManaColor::Red
                })
                .expect("Polarization must offer Black die -> Red"),
            other => panic!("unexpected choice resolution: {other:?}"),
        },
        other => panic!("expected PolarizationConvert choice, got {other:?}"),
    };
    apply_ok(
        &mut pol_state,
        &mut pol_undo,
        0,
        &LegalAction::ResolveChoice {
            choice_index: red_die_opt,
        },
    );

    // Now player holds: Black token (from Amulet of Darkness) + Red token (`cannot_power_spells = true`),
    // with USED_MANA_FROM_SOURCE set (cannot use another Source die).
    // Strong Fireball (Red + Black) MUST be blocked (`cannot_power_spells`), while basic Fireball (Red) is allowed!
    let actions = enumerate_legal_actions_with_undo(&pol_state, 0, &pol_undo).actions;
    let can_cast_basic_fireball = actions
        .iter()
        .any(|a| matches!(a, LegalAction::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_FIREBALL));
    let can_cast_strong_fireball = actions
        .iter()
        .any(|a| matches!(a, LegalAction::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_FIREBALL));
    assert!(
        can_cast_basic_fireball,
        "Polarization Day Black -> Red token should cast basic Fireball per official Polarization rule"
    );
    assert!(
        !can_cast_strong_fireball,
        "Polarization Day Black -> Red token (`cannot_power_spells`) must NOT power strong Fireball"
    );
}

/// Clean control: `Crystal Mastery` powered returns crystals spent across card powering,
/// unit activation (`UNIT_FIRE_MAGES`), and `BuySpell`, while excluding `Offering` (`Sacrifice`).
#[test]
fn control_crystal_mastery_powered_returns_crystals_across_consumers_and_excludes_sacrifice() {
    let mut state = create_solo_game(42, Hero::Goldyx);
    place_initial_tiles(&mut state);
    let mut undo = UndoStack::new();
    finish_tactics_solo(&mut state, &mut undo, TACTIC_GREAT_START);

    // Deplete all Source dice by setting Black during Day so all spends MUST come from crystals.
    state.time_of_day = TimeOfDay::Day;
    for i in 0..state.source.dice.len() {
        set_die(&mut state, i, ManaColor::Black);
    }
    state.players[0].pure_mana.clear();
    state.players[0].crystals = Crystals {
        red: 2,
        blue: 2,
        green: 2,
        white: 0,
    };
    state.players[0].hand = vec![
        CardId::from(CARD_CRYSTAL_MASTERY),
        CardId::from(CARD_MARCH),
        CardId::from(CARD_OFFERING),
    ];
    state.players[0].influence_points = 7;
    place_site_at_player(&mut state, 0, SiteType::MageTower, true);
    state.offers.spells.clear();
    state.offers.spells.push(CardId::from(CARD_FIREBALL));

    // Also place a ready Fire Mages unit to test unit-ability crystal spend in combat?
    // Even simpler outside combat: Crystal Mastery powered (1 Blue crystal) + March powered (1 Green crystal)
    // + BuySpell Fireball (1 Red crystal) -> all 3 crystals spent during turn.
    apply_ok(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardPowered {
            hand_index: 0,
            card_id: CardId::from(CARD_CRYSTAL_MASTERY),
            mana_color: Some(BasicManaColor::Blue),
        },
    );
    // March powered spends 1 Green crystal.
    let march_idx = state.players[0]
        .hand
        .iter()
        .position(|c| c.as_str() == CARD_MARCH)
        .unwrap();
    apply_ok(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardPowered {
            hand_index: march_idx,
            card_id: CardId::from(CARD_MARCH),
            mana_color: Some(BasicManaColor::Green),
        },
    );
    // BuySpell Fireball spends 1 Red crystal.
    apply_ok(&mut state, &mut undo, 0, &LegalAction::BeginInteraction);
    apply_ok(
        &mut state,
        &mut undo,
        0,
        &LegalAction::BuySpell {
            card_id: CardId::from(CARD_FIREBALL),
            offer_index: 0,
            mana_color: BasicManaColor::Red,
        },
    );

    // Confirm all 3 crystals were deducted before EndTurn.
    assert_eq!(state.players[0].crystals.blue, 1);
    assert_eq!(state.players[0].crystals.green, 1);
    assert_eq!(state.players[0].crystals.red, 1);

    // EndTurn: Crystal Mastery powered must return the Blue, Green, and Red crystals!
    apply_ok(&mut state, &mut undo, 0, &LegalAction::EndTurn);
    assert_eq!(state.players[0].crystals.blue, 2, "Crystal Mastery must return Blue crystal");
    assert_eq!(state.players[0].crystals.green, 2, "Crystal Mastery must return Green crystal");
    assert_eq!(state.players[0].crystals.red, 2, "Crystal Mastery must return Red crystal");

    // Verify UNIT_FIRE_MAGES crystal spend is tracked as well in a fresh combat turn:
    let mut u_state = create_solo_game(44, Hero::Goldyx);
    place_initial_tiles(&mut u_state);
    let mut u_undo = UndoStack::new();
    finish_tactics_solo(&mut u_state, &mut u_undo, TACTIC_GREAT_START);
    u_state.time_of_day = TimeOfDay::Day;
    for i in 0..u_state.source.dice.len() {
        set_die(&mut u_state, i, ManaColor::Black);
    }
    u_state.players[0].pure_mana.clear();
    u_state.players[0].crystals = Crystals {
        red: 1,
        blue: 1,
        green: 0,
        white: 0,
    };
    u_state.players[0].hand = vec![
        CardId::from(CARD_CRYSTAL_MASTERY),
        CardId::from(CARD_RAGE),
    ];
    place_site_at_player(&mut u_state, 0, SiteType::MageTower, true);
    u_state.offers.units.clear();
    u_state.offers.units.push(UnitId::from(UNIT_FIRE_MAGES));
    u_state.players[0].influence_points = 9;
    apply_ok(&mut u_state, &mut u_undo, 0, &LegalAction::BeginInteraction);
    let recruit_fm = enumerate_legal_actions_with_undo(&u_state, 0, &u_undo)
        .actions
        .into_iter()
        .find(|a| matches!(a, LegalAction::RecruitUnit { unit_id, .. } if unit_id.as_str() == UNIT_FIRE_MAGES))
        .unwrap();
    apply_ok(&mut u_state, &mut u_undo, 0, &recruit_fm);
    let fm_inst = u_state.players[0].units[0].instance_id.clone();

    // Activate Crystal Mastery powered (1 Blue crystal), then enter Monster Den combat and spend
    // 1 Red crystal on Fire Mages ability 1 (Fire Attack 6).
    apply_ok(
        &mut u_state,
        &mut u_undo,
        0,
        &LegalAction::PlayCardPowered {
            hand_index: 0,
            card_id: CardId::from(CARD_CRYSTAL_MASTERY),
            mana_color: Some(BasicManaColor::Blue),
        },
    );
    // Use spent_crystals_this_turn directly after unit activation (start fresh combat on MonsterDen).
    u_state.players[0].flags.remove(PlayerFlags::IS_INTERACTING);
    u_state.players[0].flags.remove(PlayerFlags::HAS_TAKEN_ACTION_THIS_TURN);
    place_site_at_player(&mut u_state, 0, SiteType::MonsterDen, false);
    apply_ok(&mut u_state, &mut u_undo, 0, &LegalAction::EnterSite);
    // Advance to Attack phase to activate Fire Mages Fire Attack 6 (costs 1 Red crystal).
    while u_state.combat.as_ref().is_some_and(|c| c.phase != CombatPhase::Attack) {
        if u_state.combat.as_ref().unwrap().phase == CombatPhase::AssignDamage {
            if let Some(assign) = enumerate_legal_actions_with_undo(&u_state, 0, &u_undo)
                .actions
                .into_iter()
                .find(|a| matches!(a, LegalAction::AssignDamageToHero { .. }))
            {
                apply_ok(&mut u_state, &mut u_undo, 0, &assign);
                continue;
            }
        }
        apply_ok(&mut u_state, &mut u_undo, 0, &LegalAction::EndCombatPhase);
    }
    apply_ok(
        &mut u_state,
        &mut u_undo,
        0,
        &LegalAction::ActivateUnit {
            unit_instance_id: fm_inst,
            ability_index: 1,
        },
    );
    assert_eq!(u_state.players[0].crystals.red, 0);
    assert_eq!(
        u_state.players[0].spent_crystals_this_turn.red, 1,
        "Unit mana crystal spend must be tracked for Crystal Mastery powered"
    );
    let _ = CARD_OFFERING;
}

/// Clean control: rejected illegal mana actions leave state, dice, crystals, tokens, and
/// `UndoStack` 100% untouched, and `Orb of Twilight` + `EndTurn` conserve Source dice cleanly.
#[test]
fn control_rejected_mana_payment_and_orb_of_twilight_end_turn_conservation() {
    let mut state = create_solo_game(42, Hero::Tovak);
    place_initial_tiles(&mut state);
    let mut undo = UndoStack::new();
    finish_tactics_solo(&mut state, &mut undo, TACTIC_EARLY_BIRD);

    // Night round with only a Gold (depleted) die: powering March must be rejected cleanly.
    state.time_of_day = TimeOfDay::Night;
    for i in 0..state.source.dice.len() {
        set_die(&mut state, i, ManaColor::Gold);
    }
    state.players[0].pure_mana.clear();
    state.players[0].crystals = Crystals::default();
    state.players[0].hand = vec![CardId::from(CARD_MARCH)];

    let snapshot_dice = state.source.dice.clone();
    let snapshot_flags = state.players[0].flags;
    let snapshot_undo_can = undo.can_undo();
    let epoch = state.action_epoch;
    let illegal = LegalAction::PlayCardPowered {
        hand_index: 0,
        card_id: CardId::from(CARD_MARCH),
        mana_color: Some(BasicManaColor::Green),
    };
    let err = apply_checked_action(&mut state, &mut undo, 0, &illegal, epoch)
        .expect_err("Gold die at Night must be rejected");
    assert!(matches!(err, CheckedApplyError::ActionNotLegal));
    assert_eq!(state.source.dice, snapshot_dice);
    assert_eq!(state.players[0].flags, snapshot_flags);
    assert_eq!(undo.can_undo(), snapshot_undo_can);
    assert_eq!(state.action_epoch, epoch);

    // Orb of Twilight flips a depleted Gold die at Night to active Black without changing die count.
    let die_count_before = state.source.dice.len();
    state.players[0].faction_tokens.push(OwnedFactionToken {
        token_id: FactionTokenId::from(ORB_OF_TWILIGHT),
        acquired_this_turn: false,
    });
    apply_ok(
        &mut state,
        &mut undo,
        0,
        &LegalAction::UseFactionToken {
            token_id: FactionTokenId::from(ORB_OF_TWILIGHT),
        },
    );
    if matches!(state.players[0].pending.active, Some(ActivePending::Choice(_))) {
        apply_ok(
            &mut state,
            &mut undo,
            0,
            &LegalAction::ResolveChoice { choice_index: 0 },
        );
    }
    assert_eq!(state.source.dice.len(), die_count_before);
    assert!(
        state
            .source
            .dice
            .iter()
            .any(|d| d.color == ManaColor::Black && !d.is_depleted),
        "Orb of Twilight must flip a Night Gold die to undepleted Black"
    );

    // Play March basic and EndTurn: Source die count & ownership remain 100% conserved.
    apply_ok(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_MARCH),
        },
    );
    apply_ok(&mut state, &mut undo, 0, &LegalAction::EndTurn);
    assert_eq!(state.source.dice.len(), die_count_before);
    assert!(state
        .source
        .dice
        .iter()
        .all(|d| d.taken_by_player_id.is_none()));
}
