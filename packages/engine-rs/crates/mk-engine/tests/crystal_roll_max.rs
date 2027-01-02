use std::collections::VecDeque;

use mk_data::cards::{
    CARD_BANNER_OF_COMMAND, CARD_FIREBALL, CARD_HORN_OF_WRATH, CARD_MARCH, CARD_RAGE,
    CARD_RUBY_RING, CARD_SNOWSTORM, CARD_SWIFTNESS, CARD_WOUND,
};
use mk_data::enemies::ENEMY_MINOTAUR;
use mk_data::enemy_piles::format_enemy_token_id;
use mk_data::levels::get_level_stats;
use mk_data::scenarios::{get_scenario, SCENARIO_DRUID_NIGHTS_EPIC_2P};
use mk_data::tactics::TACTIC_EARLY_BIRD;
use mk_data::units::{get_unit, UNIT_PEASANTS, UNIT_SCOUTS};
use mk_engine::action_pipeline::apply_checked_action;
use mk_engine::legal_actions::enumerate_legal_actions_with_undo;
use mk_engine::mana::MAX_CRYSTALS_PER_COLOR;
use mk_engine::setup::{create_multiplayer_game, create_solo_game, place_initial_tiles};
use mk_engine::undo::UndoStack;
use mk_types::enums::{
    BasicManaColor, Hero, ManaColor, RoundPhase, SidewaysAs, SiteType, Terrain, TileId, TimeOfDay,
    UnitState,
};
use mk_types::hex::HexCoord;
use mk_types::ids::{CardId, EnemyTokenId, TacticId, UnitId, UnitInstanceId};
use mk_types::legal_action::LegalAction;
use mk_types::pending::{ActivePending, DeferredPending, SiteReward};
use mk_types::rng::RngState;
use mk_types::state::{
    Crystals, EndTurnStage, GameState, HexState, ManaToken, ManaTokenSource, PlayerUnit, Site,
};

const ROLL_RED: u32 = 0;
const ROLL_BLUE: u32 = 1;
const ROLL_WHITE: u32 = 3;
const ROLL_GOLD: u32 = 4;
const ROLL_BLACK: u32 = 5;
const PEASANTS_INSTANCE: &str = "unit_0";

fn apply_checked(
    state: &mut GameState,
    undo: &mut UndoStack,
    player_idx: usize,
    action: &LegalAction,
) {
    let epoch = state.action_epoch;
    apply_checked_action(state, undo, player_idx, action, epoch).unwrap_or_else(|err| {
        panic!("checked action {action:?} for player {player_idx} failed: {err:?}")
    });
}

fn find_seed_for_rolls(target_rolls: &[u32]) -> u32 {
    (0..100_000u32)
        .find(|&seed| {
            let mut rng = RngState::new(seed);
            target_rolls.iter().all(|&want| rng.next_int(0, 5) == want)
        })
        .unwrap_or_else(|| panic!("failed to find RNG seed for crystal rolls {target_rolls:?}"))
}

fn maxed_crystals() -> Crystals {
    Crystals {
        red: MAX_CRYSTALS_PER_COLOR,
        blue: MAX_CRYSTALS_PER_COLOR,
        green: MAX_CRYSTALS_PER_COLOR,
        white: MAX_CRYSTALS_PER_COLOR,
    }
}

fn run_adventure_site_crystal_roll_end_turn(
    site_type: SiteType,
    crystals: Crystals,
    roll_seed: u32,
) -> (GameState, UndoStack, i32) {
    let mut state = create_solo_game(42, Hero::Arythea);
    place_initial_tiles(&mut state);
    let mut undo = UndoStack::new();

    assert_eq!(state.round_phase, RoundPhase::TacticsSelection);
    apply_checked(
        &mut state,
        &mut undo,
        0,
        &LegalAction::SelectTactic {
            tactic_id: TacticId::from(TACTIC_EARLY_BIRD),
        },
    );
    assert_eq!(state.round_phase, RoundPhase::PlayerTurns);

    // Deterministic unfortified brown enemies (Minotaur: armor 5, no resistances) so
    // both Monster Den (1 enemy) and Spawning Grounds (2 enemies) resolve cleanly in RangedSiege.
    state.enemy_tokens.brown_draw = vec![
        EnemyTokenId::from(format_enemy_token_id(ENEMY_MINOTAUR, 1)),
        EnemyTokenId::from(format_enemy_token_id(ENEMY_MINOTAUR, 2)),
    ];
    state.decks.artifact_deck = vec![
        CardId::from(CARD_BANNER_OF_COMMAND),
        CardId::from(CARD_RUBY_RING),
        CardId::from(CARD_HORN_OF_WRATH),
    ];
    state.decks.artifact_deck_initialized = true;

    let coord = state.players[0]
        .position
        .expect("player should have position");
    let hex = state
        .map
        .hexes
        .get_mut(&coord.key())
        .expect("hex should exist");
    hex.enemies.clear();
    hex.site = Some(Site {
        site_type,
        owner: None,
        is_conquered: false,
        is_burned: false,
        is_secret: false,
        city_color: None,
        mine_color: None,
        deep_mine_colors: None,
    });

    // Keep all Source dice basic Green so combat spends tokens only and end-of-turn
    // Source maintenance consumes 0 RNG rolls before resolve_crystal_rolls.
    state.time_of_day = TimeOfDay::Day;
    for die in &mut state.source.dice {
        die.color = ManaColor::Green;
        die.is_depleted = false;
        die.taken_by_player_id = None;
    }

    // 2x Fireball + 2x Snowstorm + matching mana tokens (= 12 Ranged elemental attack).
    state.players[0].hand = vec![
        CardId::from(CARD_FIREBALL),
        CardId::from(CARD_FIREBALL),
        CardId::from(CARD_SNOWSTORM),
        CardId::from(CARD_SNOWSTORM),
    ];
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

    apply_checked(&mut state, &mut undo, 0, &LegalAction::EnterSite);
    assert!(state.combat.is_some());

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
        apply_checked(&mut state, &mut undo, 0, &cast);
        if matches!(
            state.players[0].pending.active,
            Some(ActivePending::Choice(_))
        ) {
            apply_checked(
                &mut state,
                &mut undo,
                0,
                &LegalAction::ResolveChoice { choice_index: 0 },
            );
        }
    }

    let enemy_count = state.combat.as_ref().map_or(0, |c| c.enemies.len());
    for idx in 0..enemy_count {
        apply_checked(&mut state, &mut undo, 0, &LegalAction::SubsetSelect { index: idx });
    }
    if matches!(
        state.players[0].pending.active,
        Some(ActivePending::SubsetSelection(_))
    ) {
        apply_checked(&mut state, &mut undo, 0, &LegalAction::SubsetConfirm);
    }
    apply_checked(&mut state, &mut undo, 0, &LegalAction::ResolveAttack);
    if state.combat.is_some() {
        apply_checked(&mut state, &mut undo, 0, &LegalAction::EndCombatPhase);
    }
    assert!(state.combat.is_none(), "Adventure site combat must be won");
    assert!(
        !state.players[0].pending.deferred.is_empty(),
        "Adventure site victory must queue deferred rewards"
    );

    // Stay 1 Fame below Level 3 (threshold 8) so a spurious +1 Fame also surfaces as a
    // spurious Level 3 jump, while a real Black roll cleanly unlocks Level 3.
    let stats_l2 = get_level_stats(2);
    state.players[0].level = 2;
    state.players[0].command_tokens = stats_l2.command_slots;
    state.players[0].fame = 7;
    let fame_before_end_turn = state.players[0].fame;
    state.players[0].crystals = crystals;
    state.rng = RngState::new(roll_seed);

    apply_checked(&mut state, &mut undo, 0, &LegalAction::EndTurn);
    (state, undo, fame_before_end_turn)
}

fn run_druid_nights_incantation_end_turn(
    crystals: Crystals,
    roll_seed: u32,
) -> (GameState, UndoStack, i32) {
    let config = get_scenario(SCENARIO_DRUID_NIGHTS_EPIC_2P).expect("druid nights epic 2p");
    let mut state = create_multiplayer_game(
        77,
        &[Hero::Arythea, Hero::Tovak],
        config,
        SCENARIO_DRUID_NIGHTS_EPIC_2P,
    );
    state.round = 6; // Epic Night 3: 1 Brown + 1 Red enemy, 3 Incantation crystal rolls.
    state.time_of_day = TimeOfDay::Night;
    state.round_phase = RoundPhase::PlayerTurns;
    for player in &mut state.players {
        player.selected_tactic = Some(TacticId::from(TACTIC_EARLY_BIRD));
        player.hand = vec![
            CardId::from(CARD_MARCH),
            CardId::from(CARD_RAGE),
            CardId::from(CARD_SWIFTNESS),
        ];
    }

    let glade = HexCoord::new(5, 0);
    let p0_id = state.players[0].id.clone();
    state.map.hexes.insert(
        glade.key(),
        HexState {
            coord: glade,
            terrain: Terrain::Plains,
            tile_id: TileId::Countryside1,
            site: Some(Site {
                site_type: SiteType::MagicalGlade,
                owner: None,
                is_conquered: false,
                is_burned: false,
                is_secret: false,
                city_color: None,
                mine_color: None,
                deep_mine_colors: None,
            }),
            rampaging_enemies: Default::default(),
            enemies: Default::default(),
            ruins_token: None,
            shield_tokens: vec![p0_id],
        },
    );
    state.players[0].position = Some(glade);

    let mut undo = UndoStack::new();
    apply_checked(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardSideways {
            hand_index: 0,
            card_id: CardId::from(CARD_MARCH),
            sideways_as: SidewaysAs::Move,
        },
    );
    apply_checked(&mut state, &mut undo, 0, &LegalAction::PerformIncantation);
    assert!(state.combat.is_some());

    // Finish the Incantation combat through legal actions (skipping attacks/blocks).
    for _ in 0..16 {
        if state.combat.is_none() {
            break;
        }
        let legal = enumerate_legal_actions_with_undo(&state, 0, &undo).actions;
        let next = legal
            .iter()
            .find(|a| matches!(a, LegalAction::EndCombatPhase))
            .or_else(|| {
                legal
                    .iter()
                    .find(|a| matches!(a, LegalAction::AssignDamageToHero { .. }))
            })
            .cloned()
            .unwrap_or_else(|| panic!("expected combat progression action, got {legal:?}"));
        apply_checked(&mut state, &mut undo, 0, &next);
    }
    assert!(state.combat.is_none());
    assert_eq!(state.players[0].pending_incantation_crystal_rolls, 3);

    // Remove wounds taken during combat so MagicalGlade end-of-turn step does not prompt.
    state.players[0]
        .hand
        .retain(|card| card.as_str() != CARD_WOUND);
    state.players[0]
        .discard
        .retain(|card| card.as_str() != CARD_WOUND);
    state.players[0].level = 2;
    state.players[0].command_tokens = get_level_stats(2).command_slots;
    state.players[0].fame = 7;
    let fame_before_end_turn = state.players[0].fame;
    state.players[0].crystals = crystals;
    state.rng = RngState::new(roll_seed);

    apply_checked(&mut state, &mut undo, 0, &LegalAction::EndTurn);
    (state, undo, fame_before_end_turn)
}

#[test]
fn crystal_roll_gold_at_max_crystals_awards_no_fame_and_does_not_deadlock() {
    let gold_then_red = find_seed_for_rolls(&[ROLL_GOLD, ROLL_RED]);
    let maxed = maxed_crystals();
    let (state, _undo, fame_before) =
        run_adventure_site_crystal_roll_end_turn(SiteType::MonsterDen, maxed, gold_then_red);

    assert_eq!(
        state.players[0].fame, fame_before,
        "Gold crystal roll at 3/3/3/3 crystals must award 0 Fame"
    );
    assert_eq!(
        state.players[0].level, 2,
        "Gold crystal roll at 3/3/3/3 crystals must not trigger a spurious level-up"
    );
    assert!(
        state.players[0].pending.active.is_none(),
        "Gold crystal roll at 3/3/3/3 crystals must not leave an unresolvable pending"
    );
    assert_eq!(state.players[0].end_turn_step, EndTurnStage::Start);
    assert_eq!(state.players[0].crystals, maxed);
    assert!(
        state.players[0].pure_mana.is_empty(),
        "Overflow mana tokens must not leak after end-of-turn crystal rolls"
    );
}

#[test]
fn control_crystal_roll_gold_below_max_prompts_color_with_zero_fame() {
    let gold_then_red = find_seed_for_rolls(&[ROLL_GOLD, ROLL_RED]);
    let almost_maxed = Crystals {
        red: MAX_CRYSTALS_PER_COLOR,
        blue: MAX_CRYSTALS_PER_COLOR,
        green: MAX_CRYSTALS_PER_COLOR,
        white: MAX_CRYSTALS_PER_COLOR - 1,
    };
    let (mut state, mut undo, fame_before) =
        run_adventure_site_crystal_roll_end_turn(SiteType::MonsterDen, almost_maxed, gold_then_red);

    assert!(
        matches!(
            state.players[0].pending.active,
            Some(ActivePending::CrystalRollColorChoice { remaining_rolls: 1 })
        ),
        "Gold roll with room in White must pause on CrystalRollColorChoice"
    );
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo).actions;
    assert_eq!(
        legal,
        vec![LegalAction::ResolveCrystalRollColor {
            color: BasicManaColor::White,
        }],
        "Only uncapped White should be offered for CrystalRollColorChoice"
    );

    apply_checked(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ResolveCrystalRollColor {
            color: BasicManaColor::White,
        },
    );

    assert_eq!(state.players[0].crystals, maxed_crystals());
    assert_eq!(state.players[0].fame, fame_before);
    assert_eq!(state.players[0].level, 2);
    assert!(state.players[0].pending.active.is_none());
    assert_eq!(state.players[0].end_turn_step, EndTurnStage::Start);
    assert!(state.players[0].pure_mana.is_empty());
}

#[test]
fn control_crystal_roll_black_at_max_crystals_still_awards_one_fame() {
    let black_then_red = find_seed_for_rolls(&[ROLL_BLACK, ROLL_RED]);
    let maxed = maxed_crystals();
    let (state, _undo, fame_before) =
        run_adventure_site_crystal_roll_end_turn(SiteType::MonsterDen, maxed, black_then_red);

    assert_eq!(
        state.players[0].fame,
        fame_before + 1,
        "Black crystal roll at 3/3/3/3 crystals must still award +1 Fame"
    );
    assert_eq!(state.players[0].level, 3);
    assert_eq!(state.players[0].command_tokens, get_level_stats(3).command_slots);
    assert!(state.players[0].pending.active.is_none());
    assert_eq!(state.players[0].end_turn_step, EndTurnStage::Start);
    assert_eq!(state.players[0].crystals, maxed);
    assert!(state.players[0].pure_mana.is_empty());
}

#[test]
fn control_crystal_roll_basic_at_max_crystals_awards_zero_fame_and_zero_tokens() {
    let red_then_blue = find_seed_for_rolls(&[ROLL_RED, ROLL_BLUE]);
    let maxed = maxed_crystals();
    let (state, _undo, fame_before) =
        run_adventure_site_crystal_roll_end_turn(SiteType::MonsterDen, maxed, red_then_blue);

    assert_eq!(state.players[0].fame, fame_before);
    assert_eq!(state.players[0].level, 2);
    assert!(state.players[0].pending.active.is_none());
    assert_eq!(state.players[0].end_turn_step, EndTurnStage::Start);
    assert_eq!(state.players[0].crystals, maxed);
    assert!(state.players[0].pure_mana.is_empty());
}

#[test]
fn spawning_grounds_maxed_gold_rolls_continue_cleanly_and_only_black_awards_fame() {
    let gold_gold_black = find_seed_for_rolls(&[ROLL_GOLD, ROLL_GOLD, ROLL_BLACK]);
    let maxed = maxed_crystals();
    let (mut state, mut undo, fame_before) = run_adventure_site_crystal_roll_end_turn(
        SiteType::SpawningGrounds,
        maxed,
        gold_gold_black,
    );

    assert!(
        matches!(
            state.players[0].pending.active,
            Some(ActivePending::ArtifactSelection(_))
        ),
        "Spawning Grounds must resolve ArtifactSelection before CrystalRoll(3)"
    );
    apply_checked(
        &mut state,
        &mut undo,
        0,
        &LegalAction::SelectArtifact {
            card_id: CardId::from(CARD_BANNER_OF_COMMAND),
        },
    );

    // Rolls 1 & 2 (Gold at 3/3/3/3) grant 0 Fame and continue; Roll 3 (Black) grants +1 Fame.
    assert_eq!(
        state.players[0].fame,
        fame_before + 1,
        "Only the Black die should award +1 Fame (not the two Gold dice at max crystals)"
    );
    assert_eq!(state.players[0].level, 3);
    assert!(state.players[0].pending.active.is_none());
    assert_eq!(state.players[0].end_turn_step, EndTurnStage::Start);
    assert_eq!(state.players[0].crystals, maxed);
    assert!(state.players[0].pure_mana.is_empty());
    assert!(
        state.players[0]
            .hand
            .iter()
            .chain(state.players[0].deck.iter())
            .any(|c| c.as_str() == CARD_BANNER_OF_COMMAND),
        "Chosen Spawning Grounds artifact must be granted before draw-up"
    );
}

#[test]
fn spawning_grounds_all_gold_rolls_at_max_crystals_grant_zero_fame_without_deadlock() {
    let three_golds = find_seed_for_rolls(&[ROLL_GOLD, ROLL_GOLD, ROLL_GOLD]);
    let maxed = maxed_crystals();
    let (mut state, mut undo, fame_before) =
        run_adventure_site_crystal_roll_end_turn(SiteType::SpawningGrounds, maxed, three_golds);

    apply_checked(
        &mut state,
        &mut undo,
        0,
        &LegalAction::SelectArtifact {
            card_id: CardId::from(CARD_RUBY_RING),
        },
    );

    assert_eq!(state.players[0].fame, fame_before);
    assert_eq!(state.players[0].level, 2);
    assert!(state.players[0].pending.active.is_none());
    assert_eq!(state.players[0].end_turn_step, EndTurnStage::Start);
    assert_eq!(state.players[0].crystals, maxed);
    assert!(state.players[0].pure_mana.is_empty());
}

#[test]
fn crystal_roll_capping_mid_sequence_via_gold_choice_skips_second_gold_with_no_fame() {
    let gold_then_gold = find_seed_for_rolls(&[ROLL_GOLD, ROLL_GOLD]);
    let almost_maxed = Crystals {
        red: MAX_CRYSTALS_PER_COLOR,
        blue: MAX_CRYSTALS_PER_COLOR,
        green: MAX_CRYSTALS_PER_COLOR,
        white: MAX_CRYSTALS_PER_COLOR - 1,
    };
    let (mut state, mut undo, fame_before) = run_adventure_site_crystal_roll_end_turn(
        SiteType::MonsterDen,
        almost_maxed,
        gold_then_gold,
    );

    assert!(matches!(
        state.players[0].pending.active,
        Some(ActivePending::CrystalRollColorChoice { remaining_rolls: 1 })
    ));
    apply_checked(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ResolveCrystalRollColor {
            color: BasicManaColor::White,
        },
    );

    // Picking White capped crystals at 3/3/3/3; the resumed second Gold roll must grant 0 Fame.
    assert_eq!(state.players[0].crystals, maxed_crystals());
    assert_eq!(state.players[0].fame, fame_before);
    assert_eq!(state.players[0].level, 2);
    assert!(state.players[0].pending.active.is_none());
    assert_eq!(state.players[0].end_turn_step, EndTurnStage::Start);
    assert!(state.players[0].pure_mana.is_empty());
}

#[test]
fn crystal_roll_capping_mid_sequence_via_basic_roll_skips_subsequent_gold_with_no_fame() {
    let white_then_gold = find_seed_for_rolls(&[ROLL_WHITE, ROLL_GOLD]);
    let almost_maxed = Crystals {
        red: MAX_CRYSTALS_PER_COLOR,
        blue: MAX_CRYSTALS_PER_COLOR,
        green: MAX_CRYSTALS_PER_COLOR,
        white: MAX_CRYSTALS_PER_COLOR - 1,
    };
    let (state, _undo, fame_before) = run_adventure_site_crystal_roll_end_turn(
        SiteType::MonsterDen,
        almost_maxed,
        white_then_gold,
    );

    // Roll 1 (White) filled the last open crystal slot; Roll 2 (Gold) must grant 0 Fame.
    assert_eq!(state.players[0].crystals, maxed_crystals());
    assert_eq!(state.players[0].fame, fame_before);
    assert_eq!(state.players[0].level, 2);
    assert!(state.players[0].pending.active.is_none());
    assert_eq!(state.players[0].end_turn_step, EndTurnStage::Start);
    assert!(state.players[0].pure_mana.is_empty());
}

#[test]
fn druid_nights_incantation_gold_rolls_at_max_crystals_award_no_fame() {
    let maxed = maxed_crystals();

    // 1. All 3 Incantation crystal rolls hit Gold at 3/3/3/3 -> +0 Fame, no deadlock.
    let three_golds = find_seed_for_rolls(&[ROLL_GOLD, ROLL_GOLD, ROLL_GOLD]);
    let (state, _undo, fame_before) = run_druid_nights_incantation_end_turn(maxed, three_golds);
    assert_eq!(state.players[0].fame, fame_before);
    assert_eq!(state.players[0].level, 2);
    assert_eq!(state.players[0].pending_incantation_crystal_rolls, 0);
    assert!(state.players[0].pending.active.is_none());
    assert_eq!(state.players[0].end_turn_step, EndTurnStage::Start);
    assert_eq!(state.current_player_index, 1);
    assert_eq!(state.players[0].crystals, maxed);
    assert!(state.players[0].pure_mana.is_empty());

    // 2. (Gold, Gold, Black) at 3/3/3/3 -> +1 Fame solely from Black, turn advances cleanly.
    let gold_gold_black = find_seed_for_rolls(&[ROLL_GOLD, ROLL_GOLD, ROLL_BLACK]);
    let (state, _undo, fame_before) = run_druid_nights_incantation_end_turn(maxed, gold_gold_black);
    assert_eq!(state.players[0].fame, fame_before + 1);
    assert_eq!(state.players[0].level, 3);
    assert_eq!(state.players[0].pending_incantation_crystal_rolls, 0);
    assert!(state.players[0].pending.active.is_none());
    assert_eq!(state.players[0].end_turn_step, EndTurnStage::Start);
    assert_eq!(state.current_player_index, 1);
    assert_eq!(state.players[0].crystals, maxed);
    assert!(state.players[0].pure_mana.is_empty());

    // 3. Matched control at 3/3/3/2 with (Gold, Gold, Black): first Gold prompts White,
    //    second Gold skips at 3/3/3/3 (+0 Fame), third Black awards +1 Fame.
    let almost_maxed = Crystals {
        red: MAX_CRYSTALS_PER_COLOR,
        blue: MAX_CRYSTALS_PER_COLOR,
        green: MAX_CRYSTALS_PER_COLOR,
        white: MAX_CRYSTALS_PER_COLOR - 1,
    };
    let (mut state, mut undo, fame_before) =
        run_druid_nights_incantation_end_turn(almost_maxed, gold_gold_black);
    assert!(matches!(
        state.players[0].pending.active,
        Some(ActivePending::CrystalRollColorChoice { remaining_rolls: 2 })
    ));
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo).actions;
    assert_eq!(
        legal,
        vec![LegalAction::ResolveCrystalRollColor {
            color: BasicManaColor::White,
        }]
    );
    apply_checked(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ResolveCrystalRollColor {
            color: BasicManaColor::White,
        },
    );
    assert_eq!(state.players[0].crystals, maxed);
    assert_eq!(state.players[0].fame, fame_before + 1);
    assert_eq!(state.players[0].level, 3);
    assert_eq!(state.players[0].pending_incantation_crystal_rolls, 0);
    assert!(state.players[0].pending.active.is_none());
    assert_eq!(state.players[0].end_turn_step, EndTurnStage::Start);
    assert_eq!(state.current_player_index, 1);
    assert!(state.players[0].pure_mana.is_empty());
}

#[test]
fn crystal_roll_gold_at_max_before_unit_reward_does_not_unlock_command_slot() {
    let run = |roll: u32| {
        let mut state = create_solo_game(42, Hero::Arythea);
        place_initial_tiles(&mut state);
        let mut undo = UndoStack::new();
        apply_checked(
            &mut state,
            &mut undo,
            0,
            &LegalAction::SelectTactic {
                tactic_id: TacticId::from(TACTIC_EARLY_BIRD),
            },
        );
        let stats_l2 = get_level_stats(2);
        state.players[0].level = 2;
        state.players[0].command_tokens = stats_l2.command_slots;
        state.players[0].fame = 7; // 1 Fame below Level 3 (threshold 8, 2 Command slots).
        state.players[0].crystals = maxed_crystals();
        state.players[0].units.clear();
        state.players[0].units.push(PlayerUnit {
            instance_id: UnitInstanceId::from(PEASANTS_INSTANCE),
            unit_id: UnitId::from(UNIT_PEASANTS),
            level: get_unit(UNIT_PEASANTS).expect("peasants").level,
            state: UnitState::Ready,
            wounded: false,
            poisoned: false,
            used_resistance_this_combat: false,
            used_ability_indices: Vec::new(),
            mana_token: None,
        });
        state.offers.units = vec![UnitId::from(UNIT_SCOUTS)];
        state.players[0].hand = vec![CardId::from(CARD_MARCH)];
        state.players[0]
            .pending
            .deferred
            .push(DeferredPending::Rewards(VecDeque::from([
                SiteReward::CrystalRoll { count: 1 },
                SiteReward::Unit,
            ])));

        apply_checked(
            &mut state,
            &mut undo,
            0,
            &LegalAction::PlayCardSideways {
                hand_index: 0,
                card_id: CardId::from(CARD_MARCH),
                sideways_as: SidewaysAs::Move,
            },
        );
        state.rng = RngState::new(find_seed_for_rolls(&[roll]));
        apply_checked(&mut state, &mut undo, 0, &LegalAction::EndTurn);
        (state, undo)
    };

    // Gold at 3/3/3/3: stays Level 2 (1 Command slot, already occupied) so Unit reward
    // must require disbanding or forfeiting — NOT direct recruitment.
    let (gold_state, gold_undo) = run(ROLL_GOLD);
    assert_eq!(gold_state.players[0].fame, 7);
    assert_eq!(gold_state.players[0].level, 2);
    assert_eq!(
        gold_state.players[0].command_tokens,
        get_level_stats(2).command_slots
    );
    let gold_legal = enumerate_legal_actions_with_undo(&gold_state, 0, &gold_undo).actions;
    assert!(
        gold_legal
            .iter()
            .any(|a| matches!(a, LegalAction::DisbandUnitForReward { .. })),
        "Full command slots after maxed Gold roll must require DisbandUnitForReward or ForfeitUnitReward"
    );
    assert!(
        !gold_legal
            .iter()
            .any(|a| matches!(a, LegalAction::SelectReward { .. })),
        "Maxed Gold roll must not spuriously unlock Level 3 Command slot for free Unit recruitment"
    );

    // Matched 1-variable control: Black at 3/3/3/3 DOES award +1 Fame -> crosses Level 3 ->
    // unlocks 2nd Command slot -> direct Unit recruitment without disbanding.
    let (black_state, black_undo) = run(ROLL_BLACK);
    assert_eq!(black_state.players[0].fame, 8);
    assert_eq!(black_state.players[0].level, 3);
    assert_eq!(
        black_state.players[0].command_tokens,
        get_level_stats(3).command_slots
    );
    let black_legal = enumerate_legal_actions_with_undo(&black_state, 0, &black_undo).actions;
    assert!(
        black_legal.iter().any(|a| matches!(
            a,
            LegalAction::SelectReward { unit_id: Some(uid), .. } if uid.as_str() == UNIT_SCOUTS
        )),
        "Black roll at 3/3/3/3 must still unlock Level 3 Command slot before Unit reward"
    );
    assert!(
        !black_legal
            .iter()
            .any(|a| matches!(a, LegalAction::DisbandUnitForReward { .. }))
    );
}
