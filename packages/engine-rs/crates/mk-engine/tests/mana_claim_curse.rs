//! Integration tests for Mana Claim sustained timing and Mana Curse (#1761).

use arrayvec::ArrayVec;
use mk_data::cards::{
    CARD_CRYSTALLIZE, CARD_FIREBALL, CARD_GOLDYX_CRYSTAL_JOY, CARD_MANA_CLAIM, CARD_MANA_STORM,
    CARD_MARCH, CARD_RAGE, CARD_RUBY_RING, CARD_RUSH_OF_ADRENALINE, CARD_SWIFTNESS, CARD_WOUND,
};
use mk_data::scenarios::{full_conquest_4p_teams, SCENARIO_FULL_CONQUEST_4P_TEAMS};
use mk_data::skills::{SKILL_ARYTHEA_POLARIZATION, SKILL_KRANG_REGENERATE};
use mk_data::units::UNIT_RED_CAPE_MONKS;
use mk_engine::action_pipeline::apply_legal_action;
use mk_engine::combat::execute_enter_combat;
use mk_engine::end_turn::end_turn;
use mk_engine::legal_actions::enumerate_legal_actions_with_undo;
use mk_engine::modifiers::{
    expire_modifiers_round_end, expire_modifiers_turn_end, expire_modifiers_turn_start,
};
use mk_engine::setup::{create_two_player_game, try_create_multiplayer_game_with_teams};
use mk_engine::undo::UndoStack;
use mk_types::enums::{
    BasicManaColor, CombatPhase, Hero, ManaColor, ManaSourceType, PvpCombatPhase,
    PvpDefenderAttendance, PvpSubPhase, RoundPhase, SiteType, Team, Terrain, TileId, TimeOfDay,
    UnitState,
};
use mk_types::events::GameEvent;
use mk_types::hex::HexCoord;
use mk_types::ids::{
    CardId, ModifierId, RuinsTokenId, SkillId, SourceDieId, UnitId, UnitInstanceId,
};
use mk_types::legal_action::{LegalAction, ManaSourceInfo};
use mk_types::modifier::{
    ActiveModifier, ModifierDuration, ModifierEffect, ModifierScope, ModifierSource, RuleOverride,
};
use mk_types::pending::{ActivePending, CardManaPayment, ChoiceResolution};
use mk_types::state::{
    Crystals, GameState, HexState, LiberationSite, ManaToken, ManaTokenSource, PlayerFlags,
    PlayerUnit, PvpCombatState, RuinsToken, Site, SourceDie,
};

const DIE_RED: &str = "die_red_curse";
const DIE_GOLD: &str = "die_gold_wild";
const DIE_BLUE: &str = "die_blue_curse";
const DIE_GREEN: &str = "die_green_curse";
const DIE_BLACK: &str = "die_black_wild";
const DIE_BLACK_2: &str = "die_black_wild_2";
const MOD_BLACK_WILD: &str = "mod_black_wild";
const MOD_EXTRA_DIE: &str = "mod_extra_die";
const UNIT_MONKS_ID: &str = "monks_0";
const ALTAR_RED_TOKEN_ID: &str = "altar_red";
const CLOAK_MOD_ID: &str = "cloak_test";
const HEROES_4: [Hero; 4] = [Hero::Arythea, Hero::Tovak, Hero::Goldyx, Hero::Norowas];

fn setup_2p_day() -> GameState {
    let mut state = create_two_player_game(42, Hero::Arythea, Hero::Tovak);
    state.round_phase = RoundPhase::PlayerTurns;
    state.time_of_day = TimeOfDay::Day;
    state.current_player_index = 0;
    state.wound_pile_count = Some(20);
    state.source.dice.clear();
    state
}

fn setup_4p_teams_day() -> GameState {
    let mut state = try_create_multiplayer_game_with_teams(
        42,
        &HEROES_4,
        Some(&[Team::TeamA, Team::TeamA, Team::TeamB, Team::TeamB]),
        full_conquest_4p_teams(),
        SCENARIO_FULL_CONQUEST_4P_TEAMS,
    )
    .expect("valid 2v2 game");
    state.round_phase = RoundPhase::PlayerTurns;
    state.time_of_day = TimeOfDay::Day;
    state.current_player_index = 0;
    state.wound_pile_count = Some(20);
    state.source.dice.clear();
    state
}

fn source_die(id: &str, color: ManaColor) -> SourceDie {
    SourceDie {
        id: SourceDieId::from(id),
        color,
        is_depleted: false,
        taken_by_player_id: None,
    }
}

fn mana_token(color: ManaColor) -> ManaToken {
    ManaToken {
        color,
        source: ManaTokenSource::Effect,
        cannot_power_spells: false,
    }
}

fn count_wounds_in_hand(state: &GameState, player_idx: usize) -> usize {
    state.players[player_idx]
        .hand
        .iter()
        .filter(|c| c.as_str() == CARD_WOUND)
        .count()
}

fn play_basic(hand_index: usize, card_id: &str) -> LegalAction {
    LegalAction::PlayCardBasic {
        hand_index,
        card_id: CardId::from(card_id),
    }
}

fn play_powered(
    hand_index: usize,
    card_id: &str,
    mana_color: Option<BasicManaColor>,
) -> LegalAction {
    LegalAction::PlayCardPowered {
        hand_index,
        card_id: CardId::from(card_id),
        mana_color,
    }
}

fn apply_action(
    state: &mut GameState,
    undo: &mut UndoStack,
    player_idx: usize,
    action: &LegalAction,
) -> Vec<GameEvent> {
    let legal = enumerate_legal_actions_with_undo(state, player_idx, undo);
    assert!(
        legal.actions.contains(action),
        "expected action {action:?} to be legal"
    );
    apply_legal_action(state, undo, player_idx, action, legal.epoch)
        .expect("legal action must succeed")
        .events
}

fn cast_mana_curse(
    state: &mut GameState,
    undo: &mut UndoStack,
    caster_idx: usize,
    die_id: &str,
    die_color: ManaColor,
    mode_index: usize,
) {
    let prev_time = state.time_of_day;
    state.time_of_day = TimeOfDay::Night;
    state.source.dice = vec![source_die(die_id, die_color)];
    state.players[caster_idx].hand = vec![CardId::from(CARD_MANA_CLAIM)];
    state.players[caster_idx].pure_mana =
        vec![mana_token(ManaColor::Blue), mana_token(ManaColor::Black)];
    state.current_player_index = caster_idx as u32;

    let legal = enumerate_legal_actions_with_undo(state, caster_idx, undo);
    let cast = legal
        .actions
        .iter()
        .find(|a| matches!(a, LegalAction::PlayCardPowered { hand_index: 0, .. }))
        .cloned()
        .expect("powered Mana Claim must be legal");
    apply_legal_action(state, undo, caster_idx, &cast, legal.epoch).unwrap();

    while let Some(ActivePending::Choice(choice)) = &state.players[caster_idx].pending.active {
        if matches!(choice.resolution, ChoiceResolution::ManaSourceSelect { .. }) {
            apply_action(
                state,
                undo,
                caster_idx,
                &LegalAction::ResolveChoice { choice_index: 0 },
            );
        } else {
            break;
        }
    }
    apply_action(
        state,
        undo,
        caster_idx,
        &LegalAction::ResolveChoice {
            choice_index: mode_index,
        },
    );
    state.time_of_day = prev_time;
}

fn enter_dummy_combat(state: &mut GameState, player_idx: usize) {
    let coord = HexCoord::new(0, 0);
    state.players[player_idx].position = Some(coord);
    execute_enter_combat(
        state,
        player_idx,
        &[mk_types::ids::EnemyTokenId::from(
            mk_data::enemy_piles::format_enemy_token_id(mk_data::enemies::ENEMY_PROWLERS, 1),
        )],
        false,
        None,
        mk_engine::combat::EnterCombatOptions::default(),
    )
    .expect("enter combat");
    if let Some(combat) = state.combat.as_deref_mut() {
        combat.phase = CombatPhase::Block;
    }
}

fn red_cape_monks() -> PlayerUnit {
    PlayerUnit {
        instance_id: UnitInstanceId::from(UNIT_MONKS_ID),
        unit_id: UnitId::from(UNIT_RED_CAPE_MONKS),
        level: 2,
        state: UnitState::Ready,
        wounded: false,
        poisoned: false,
        used_resistance_this_combat: false,
        used_ability_indices: Vec::new(),
        mana_token: None,
    }
}

fn push_curse_mod(state: &mut GameState, caster_idx: usize, color: BasicManaColor, die_id: &str) {
    let caster_id = state.players[caster_idx].id.clone();
    mk_engine::modifiers::push_modifier(
        state,
        caster_idx,
        "mana_curse",
        ModifierSource::Card {
            card_id: CardId::from(CARD_MANA_CLAIM),
            player_id: caster_id,
        },
        ModifierDuration::Round,
        ModifierScope::OtherPlayers,
        ModifierEffect::ManaCurse {
            color,
            claimed_die_id: SourceDieId::from(die_id),
            wounded_player_ids_this_turn: Vec::new(),
        },
    );
}

fn ensure_hex(state: &mut GameState, coord: HexCoord, terrain: Terrain, site: Option<Site>) {
    state.map.hexes.insert(
        coord.key(),
        HexState {
            coord,
            terrain,
            tile_id: TileId::StartingA,
            site,
            rampaging_enemies: ArrayVec::new(),
            enemies: ArrayVec::new(),
            ruins_token: None,
            shield_tokens: Vec::new(),
        },
    );
}

#[test]
fn mana_curse_gold_as_wild_covers_single_either_and_any_basic() {
    // (a) Gold die powering CARD_RAGE (PoweredBy::Single(Red)) triggers Red curse.
    let mut state = setup_2p_day();
    let mut undo = UndoStack::new();
    cast_mana_curse(&mut state, &mut undo, 0, DIE_RED, ManaColor::Red, 0);
    state.current_player_index = 1;
    state.source.dice.push(source_die(DIE_GOLD, ManaColor::Gold));
    state.players[1].hand = vec![CardId::from(CARD_RAGE)];
    state.players[1].pure_mana.clear();

    enter_dummy_combat(&mut state, 1);
    if let Some(combat) = state.combat.as_deref_mut() {
        combat.phase = CombatPhase::Attack;
    }
    let events = apply_action(
        &mut state,
        &mut undo,
        1,
        &play_powered(0, CARD_RAGE, Some(BasicManaColor::Red)),
    );
    assert_eq!(count_wounds_in_hand(&state, 1), 1);
    assert_eq!(
        events
            .iter()
            .filter(
                |e| matches!(e, GameEvent::WoundTaken { player_id } if *player_id == state.players[1].id)
            )
            .count(),
        1
    );

    // (b1) Gold die powering CARD_RUSH_OF_ADRENALINE (PoweredBy::Either(Red, Green)) as Red triggers Red curse.
    let mut state = setup_2p_day();
    let mut undo = UndoStack::new();
    push_curse_mod(&mut state, 0, BasicManaColor::Red, DIE_RED);
    state.current_player_index = 1;
    state.source.dice = vec![source_die(DIE_GOLD, ManaColor::Gold)];
    state.players[1].hand = vec![CardId::from(CARD_RUSH_OF_ADRENALINE)];
    state.players[1].pure_mana.clear();
    apply_action(
        &mut state,
        &mut undo,
        1,
        &play_powered(0, CARD_RUSH_OF_ADRENALINE, Some(BasicManaColor::Red)),
    );
    // Gold-as-wild triggers the Red curse (1 hand wound taken), which Rush of Adrenaline
    // Powered immediately throws away retroactively (#1759).
    assert_eq!(state.players[1].wounds_received_this_turn.hand, 1);
    assert_eq!(count_wounds_in_hand(&state, 1), 0);
    assert!(state.players[1]
        .removed_cards
        .iter()
        .any(|c| c.as_str() == CARD_WOUND));

    // (b2) Gold die powering CARD_RUSH_OF_ADRENALINE as Green does NOT trigger Red curse.
    let mut state = setup_2p_day();
    let mut undo = UndoStack::new();
    push_curse_mod(&mut state, 0, BasicManaColor::Red, DIE_RED);
    state.current_player_index = 1;
    state.source.dice = vec![source_die(DIE_GOLD, ManaColor::Gold)];
    state.players[1].hand = vec![CardId::from(CARD_RUSH_OF_ADRENALINE)];
    state.players[1].pure_mana.clear();
    apply_action(
        &mut state,
        &mut undo,
        1,
        &play_powered(0, CARD_RUSH_OF_ADRENALINE, Some(BasicManaColor::Green)),
    );
    assert_eq!(state.players[1].wounds_received_this_turn.hand, 0);
    assert_eq!(count_wounds_in_hand(&state, 1), 0);

    // (c1) Gold die powering CARD_RUSH_OF_ADRENALINE (PoweredBy::Either(Red, Green)) as Red via ManaSourceSelect triggers Red curse.
    // Note: no card in mk-data currently uses PoweredBy::AnyBasic after Crystal Joy became Blue-only (#1774).
    let mut state = setup_2p_day();
    let mut undo = UndoStack::new();
    push_curse_mod(&mut state, 0, BasicManaColor::Red, DIE_RED);
    state.current_player_index = 1;
    state.source.dice = vec![source_die(DIE_GOLD, ManaColor::Gold)];
    state.players[1].pure_mana = vec![mana_token(ManaColor::Red)];
    state.players[1].hand = vec![CardId::from(CARD_RUSH_OF_ADRENALINE)];
    state.players[1].discard = vec![CardId::from(CARD_MARCH)];
    apply_action(
        &mut state,
        &mut undo,
        1,
        &play_powered(0, CARD_RUSH_OF_ADRENALINE, Some(BasicManaColor::Red)),
    );
    let gold_idx = match &state.players[1].pending.active {
        Some(ActivePending::Choice(choice)) => match &choice.resolution {
            ChoiceResolution::ManaSourceSelect {
                payments,
                target_color,
                ..
            } => {
                assert_eq!(*target_color, Some(BasicManaColor::Red));
                payments
                    .iter()
                    .position(|p| p.colored_source().color() == ManaColor::Gold)
                    .expect("Gold die payment must be offered")
            }
            other => panic!("expected ManaSourceSelect, got {other:?}"),
        },
        other => panic!("expected pending ManaSourceSelect, got {other:?}"),
    };
    apply_action(
        &mut state,
        &mut undo,
        1,
        &LegalAction::ResolveChoice {
            choice_index: gold_idx,
        },
    );
    // Rush of Adrenaline Powered throws away the hand wound retroactively (#1759).
    assert_eq!(state.players[1].wounds_received_this_turn.hand, 1);
    assert_eq!(count_wounds_in_hand(&state, 1), 0);
    assert!(state.players[1]
        .removed_cards
        .iter()
        .any(|c| c.as_str() == CARD_WOUND));

    // (c2) Gold die powering CARD_GOLDYX_CRYSTAL_JOY as Blue does NOT trigger Red curse.
    let mut state = setup_2p_day();
    let mut undo = UndoStack::new();
    push_curse_mod(&mut state, 0, BasicManaColor::Red, DIE_RED);
    state.current_player_index = 1;
    state.source.dice = vec![source_die(DIE_GOLD, ManaColor::Gold)];
    state.players[1].pure_mana.clear();
    state.players[1].hand = vec![CardId::from(CARD_GOLDYX_CRYSTAL_JOY)];
    state.players[1].discard = vec![CardId::from(CARD_MARCH)];
    apply_action(
        &mut state,
        &mut undo,
        1,
        &play_powered(0, CARD_GOLDYX_CRYSTAL_JOY, Some(BasicManaColor::Blue)),
    );
    assert_eq!(count_wounds_in_hand(&state, 1), 0);
}

#[test]
fn mana_curse_triggers_on_endless_ring_crystal_buy_spell_altar_crystallize_and_regenerate() {
    // (a) Ruby Ring endless Red mana powering CARD_RAGE.
    let mut state = setup_2p_day();
    let mut undo = UndoStack::new();
    push_curse_mod(&mut state, 0, BasicManaColor::Red, DIE_RED);
    state.current_player_index = 1;
    let p1_id = state.players[1].id.clone();
    mk_engine::modifiers::push_modifier(
        &mut state,
        1,
        "ruby_ring_endless",
        ModifierSource::Card {
            card_id: CardId::from(CARD_RUBY_RING),
            player_id: p1_id,
        },
        ModifierDuration::Round,
        ModifierScope::SelfScope,
        ModifierEffect::EndlessMana {
            colors: vec![ManaColor::Red],
        },
    );
    state.players[1].hand = vec![CardId::from(CARD_RAGE)];
    state.players[1].pure_mana.clear();
    enter_dummy_combat(&mut state, 1);
    if let Some(combat) = state.combat.as_deref_mut() {
        combat.phase = CombatPhase::Attack;
    }
    apply_action(
        &mut state,
        &mut undo,
        1,
        &play_powered(0, CARD_RAGE, Some(BasicManaColor::Red)),
    );
    assert_eq!(count_wounds_in_hand(&state, 1), 1);

    // (b) Red crystal activating Red Cape Monks.
    let mut state = setup_2p_day();
    let mut undo = UndoStack::new();
    push_curse_mod(&mut state, 0, BasicManaColor::Red, DIE_RED);
    state.current_player_index = 1;
    state.players[1].crystals.red = 1;
    state.players[1].units.push(red_cape_monks());
    enter_dummy_combat(&mut state, 1);
    apply_action(
        &mut state,
        &mut undo,
        1,
        &LegalAction::ActivateUnit {
            unit_instance_id: UnitInstanceId::from(UNIT_MONKS_ID),
            ability_index: 3,
        },
    );
    assert_eq!(count_wounds_in_hand(&state, 1), 1);

    // (c) Red token on BuySpell.
    let mut state = setup_2p_day();
    let mut undo = UndoStack::new();
    push_curse_mod(&mut state, 0, BasicManaColor::Red, DIE_RED);
    state.current_player_index = 1;
    let tower = HexCoord::new(1, 0);
    let p1_id = state.players[1].id.clone();
    ensure_hex(
        &mut state,
        tower,
        Terrain::Hills,
        Some(Site {
            site_type: SiteType::MageTower,
            owner: Some(p1_id),
            is_conquered: true,
            is_burned: false,
            is_secret: false,
            city_color: None,
            mine_color: None,
            deep_mine_colors: None,
        }),
    );
    state.players[1].position = Some(tower);
    state.players[1].flags.insert(PlayerFlags::IS_INTERACTING);
    state.players[1].influence_points = 10;
    state.players[1].pure_mana = vec![mana_token(ManaColor::Red)];
    state.offers.spells = vec![CardId::from(CARD_FIREBALL)];
    apply_action(
        &mut state,
        &mut undo,
        1,
        &LegalAction::BuySpell {
            card_id: CardId::from(CARD_FIREBALL),
            offer_index: 0,
            mana_color: BasicManaColor::Red,
        },
    );
    assert_eq!(count_wounds_in_hand(&state, 1), 1);

    // (d) Gold tokens paying Red AltarTribute trigger Red curse.
    let mut state = setup_2p_day();
    let mut undo = UndoStack::new();
    push_curse_mod(&mut state, 0, BasicManaColor::Red, DIE_RED);
    state.current_player_index = 1;
    let ruins_hex = HexCoord::new(1, 0);
    ensure_hex(
        &mut state,
        ruins_hex,
        Terrain::Plains,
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
    if let Some(hex) = state.map.hexes.get_mut(&ruins_hex.key()) {
        hex.ruins_token = Some(RuinsToken {
            token_id: RuinsTokenId::from(ALTAR_RED_TOKEN_ID),
            is_revealed: true,
        });
    }
    state.players[1].position = Some(ruins_hex);
    state.players[1].pure_mana = vec![
        mana_token(ManaColor::Gold),
        mana_token(ManaColor::Gold),
        mana_token(ManaColor::Gold),
    ];
    apply_action(
        &mut state,
        &mut undo,
        1,
        &LegalAction::AltarTribute {
            mana_sources: vec![
                ManaSourceInfo {
                    source_type: ManaSourceType::Token,
                    color: ManaColor::Gold,
                    die_id: None,
                };
                3
            ],
        },
    );
    assert_eq!(count_wounds_in_hand(&state, 1), 1);

    // (e) Red token on Regenerate triggers Red curse.
    let mut state = setup_2p_day();
    let mut undo = UndoStack::new();
    push_curse_mod(&mut state, 0, BasicManaColor::Red, DIE_RED);
    state.current_player_index = 1;
    state.players[1].skills = vec![SkillId::from(SKILL_KRANG_REGENERATE)];
    state.players[1].hand = vec![CardId::from(CARD_WOUND)];
    state.players[1].pure_mana = vec![mana_token(ManaColor::Red)];
    apply_action(
        &mut state,
        &mut undo,
        1,
        &LegalAction::UseSkill {
            skill_id: SkillId::from(SKILL_KRANG_REGENERATE),
        },
    );
    // Regenerate heals the starting wound, then the Red curse adds 1 wound back.
    assert_eq!(count_wounds_in_hand(&state, 1), 1);

    // (f) Gold token on Regenerate (untyped) does NOT trigger Red curse.
    let mut state = setup_2p_day();
    let mut undo = UndoStack::new();
    push_curse_mod(&mut state, 0, BasicManaColor::Red, DIE_RED);
    state.current_player_index = 1;
    state.players[1].skills = vec![SkillId::from(SKILL_KRANG_REGENERATE)];
    state.players[1].hand = vec![CardId::from(CARD_WOUND)];
    state.players[1].pure_mana = vec![mana_token(ManaColor::Gold)];
    apply_action(
        &mut state,
        &mut undo,
        1,
        &LegalAction::UseSkill {
            skill_id: SkillId::from(SKILL_KRANG_REGENERATE),
        },
    );
    assert_eq!(count_wounds_in_hand(&state, 1), 0);

    // (g) Red token on Crystallize triggers Red curse.
    let mut state = setup_2p_day();
    let mut undo = UndoStack::new();
    push_curse_mod(&mut state, 0, BasicManaColor::Red, DIE_RED);
    state.current_player_index = 1;
    state.players[1].hand = vec![CardId::from(CARD_CRYSTALLIZE)];
    state.players[1].pure_mana = vec![mana_token(ManaColor::Red)];
    apply_action(
        &mut state,
        &mut undo,
        1,
        &play_basic(0, CARD_CRYSTALLIZE),
    );
    assert_eq!(count_wounds_in_hand(&state, 1), 1);

    // (h) Night mana rules apply on Graveyard: Black token on SealGraveyard does NOT trigger Red curse; Red token DOES.
    for (token_color, expected_wounds) in [(ManaColor::Black, 0), (ManaColor::Red, 1)] {
        let mut state = setup_2p_day();
        let mut undo = UndoStack::new();
        push_curse_mod(&mut state, 0, BasicManaColor::Red, DIE_RED);
        state.current_player_index = 1;
        let hex = HexCoord::new(1, 0);
        ensure_hex(
            &mut state,
            hex,
            Terrain::Wasteland,
            Some(Site {
                site_type: SiteType::Graveyard,
                owner: None,
                is_conquered: false,
                is_burned: false,
                is_secret: false,
                city_color: None,
                mine_color: None,
                deep_mine_colors: None,
            }),
        );
        state.map.liberation_sites.insert(
            hex.key(),
            LiberationSite {
                coord: hex,
                site_type: SiteType::Graveyard,
                is_liberated: true,
                liberated_by: Some(state.players[1].id.clone()),
                pending_spawns: Vec::new(),
                reward: None,
                reputation_bonus: 0,
                shield_on_liberate: false,
                requires_sealing: true,
                sealed_by: None,
            },
        );
        state.players[1].position = Some(hex);
        state.players[1].pure_mana = vec![mana_token(token_color)];
        apply_action(
            &mut state,
            &mut undo,
            1,
            &LegalAction::SealGraveyard {
                mana_source: ManaSourceInfo {
                    source_type: ManaSourceType::Token,
                    color: token_color,
                    die_id: None,
                },
            },
        );
        assert_eq!(count_wounds_in_hand(&state, 1), expected_wounds);
    }
}

#[test]
fn mana_curse_once_per_turn_caster_immunity_time_bending_and_round_expiry() {
    let mut state = setup_2p_day();
    let mut undo = UndoStack::new();
    // Sustained mode (1): verify no immediate token on casting turn and ManaCurse installed.
    cast_mana_curse(&mut state, &mut undo, 0, DIE_RED, ManaColor::Red, 1);
    assert!(state.players[0].pure_mana.is_empty());

    // Caster spending Red on their own turn takes 0 wounds.
    state.players[0].pure_mana = vec![mana_token(ManaColor::Red)];
    state.players[0].hand = vec![CardId::from(CARD_CRYSTALLIZE)];
    apply_action(
        &mut state,
        &mut undo,
        0,
        &play_basic(0, CARD_CRYSTALLIZE),
    );
    assert_eq!(count_wounds_in_hand(&state, 0), 0);

    // Rival P1 spends Red 3 times on Turn 1 -> exactly 1 wound total.
    state.current_player_index = 1;
    state.players[1].pure_mana = vec![
        mana_token(ManaColor::Red),
        mana_token(ManaColor::Red),
        mana_token(ManaColor::Red),
    ];
    state.players[1].hand = vec![
        CardId::from(CARD_CRYSTALLIZE),
        CardId::from(CARD_CRYSTALLIZE),
        CardId::from(CARD_CRYSTALLIZE),
    ];
    let mut total_wound_events = 0usize;
    for _ in 0..3 {
        let events = apply_action(
            &mut state,
            &mut undo,
            1,
            &play_basic(0, CARD_CRYSTALLIZE),
        );
        total_wound_events += events
            .iter()
            .filter(
                |e| matches!(e, GameEvent::WoundTaken { player_id } if *player_id == state.players[1].id)
            )
            .count();
    }
    assert_eq!(count_wounds_in_hand(&state, 1), 1);
    assert_eq!(total_wound_events, 1);

    // Simulate consecutive turn (Time Bending): turn-end and turn-start reset tracking.
    let p1_id = state.players[1].id.clone();
    expire_modifiers_turn_end(&mut state.active_modifiers, &p1_id);
    expire_modifiers_turn_start(&mut state.active_modifiers, &p1_id);
    state.players[1].pure_mana = vec![mana_token(ManaColor::Red)];
    state.players[1].hand.push(CardId::from(CARD_CRYSTALLIZE));
    let cryst_idx = state.players[1]
        .hand
        .iter()
        .position(|c| c.as_str() == CARD_CRYSTALLIZE)
        .unwrap();
    apply_action(
        &mut state,
        &mut undo,
        1,
        &play_basic(cryst_idx, CARD_CRYSTALLIZE),
    );
    assert_eq!(count_wounds_in_hand(&state, 1), 2);

    // Ending P1's turn advances to P0's next turn, granting P0 the Sustained Red token.
    state.players[1]
        .flags
        .insert(PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN);
    state.players[0].pure_mana.clear();
    let _ = end_turn(&mut state, 1);
    assert!(state.players[0]
        .pure_mana
        .iter()
        .any(|t| t.color == ManaColor::Red));

    // Round end expires ManaCurse and ManaClaimSustained.
    expire_modifiers_round_end(&mut state.active_modifiers);
    assert!(!state.active_modifiers.iter().any(|m| matches!(
        m.effect,
        ModifierEffect::ManaCurse { .. } | ModifierEffect::ManaClaimSustained { .. }
    )));
    state.current_player_index = 1;
    state.players[1].pure_mana = vec![mana_token(ManaColor::Red)];
    state.players[1].hand.push(CardId::from(CARD_CRYSTALLIZE));
    let cryst_idx = state.players[1]
        .hand
        .iter()
        .position(|c| c.as_str() == CARD_CRYSTALLIZE)
        .unwrap();
    apply_action(
        &mut state,
        &mut undo,
        1,
        &play_basic(cryst_idx, CARD_CRYSTALLIZE),
    );
    assert_eq!(count_wounds_in_hand(&state, 1), 2);
}

#[test]
fn mana_curse_out_of_turn_exclusion_and_full_pvp_inclusion() {
    // 1. Out-of-turn limited combat (Coop City Assault / Volkare) -> 0 wounds.
    let mut state = setup_2p_day();
    let mut undo = UndoStack::new();
    push_curse_mod(&mut state, 0, BasicManaColor::Red, DIE_RED);
    state.current_player_index = 1;
    state.players[1]
        .flags
        .insert(PlayerFlags::IS_OUT_OF_TURN_LIMITED_COMBAT);
    state.players[1].crystals.red = 1;
    state.players[1].units.push(red_cape_monks());
    enter_dummy_combat(&mut state, 1);
    apply_action(
        &mut state,
        &mut undo,
        1,
        &LegalAction::ActivateUnit {
            unit_instance_id: UnitInstanceId::from(UNIT_MONKS_ID),
            ability_index: 3,
        },
    );
    assert_eq!(count_wounds_in_hand(&state, 1), 0);

    // 2. Partial PvP defense -> 0 wounds.
    let mut state = setup_2p_day();
    let mut undo = UndoStack::new();
    push_curse_mod(&mut state, 0, BasicManaColor::Red, DIE_RED);
    state.current_player_index = 1;
    state.players[1].crystals.red = 1;
    state.players[1].units.push(red_cape_monks());
    state.pvp_combat = Some(Box::new(PvpCombatState {
        aggressor_id: state.players[0].id.clone(),
        aggressor_idx: 0,
        defender_id: state.players[1].id.clone(),
        defender_idx: 1,
        combat_hex_coord: HexCoord::new(0, 0),
        aggressor_origin: Some(HexCoord::new(0, 1)),
        is_at_fortified_site: false,
        phase: PvpCombatPhase::Melee,
        sub_phase: PvpSubPhase::Block,
        current_attacker_id: Some(state.players[0].id.clone()),
        defender_attendance: Some(PvpDefenderAttendance::Partial),
        consecutive_passes: 0,
        pre_attendance_plunder_checked: true,
        pending_attack: None,
        swiftness_removed: false,
        current_attack_unit_ids: Vec::new(),
        current_attack_unit_pools: Default::default(),
        current_block_unit_ids: Vec::new(),
        current_attack_mana_spent: 0,
        last_block_reduced_to_zero_by: None,
        blocked_units_by_player: Default::default(),
        blocked_enemy_counts_by_player: Default::default(),
        possessed_attacks: Default::default(),
        deferred_melee_attacks: Default::default(),
        wounds_to_hand_by_player: Default::default(),
        non_enemy_wounds_to_hand_pre_attack: Default::default(),
    }));
    apply_action(
        &mut state,
        &mut undo,
        1,
        &LegalAction::ActivateUnit {
            unit_instance_id: UnitInstanceId::from(UNIT_MONKS_ID),
            ability_index: 3,
        },
    );
    assert_eq!(count_wounds_in_hand(&state, 1), 0);

    // 3. Full PvP defense -> 1 wound (defender took their turn in advance).
    let mut state = setup_2p_day();
    let mut undo = UndoStack::new();
    push_curse_mod(&mut state, 0, BasicManaColor::Red, DIE_RED);
    state.current_player_index = 1;
    state.players[1].crystals.red = 1;
    state.players[1].units.push(red_cape_monks());
    state.pvp_combat = Some(Box::new(PvpCombatState {
        aggressor_id: state.players[0].id.clone(),
        aggressor_idx: 0,
        defender_id: state.players[1].id.clone(),
        defender_idx: 1,
        combat_hex_coord: HexCoord::new(0, 0),
        aggressor_origin: Some(HexCoord::new(0, 1)),
        is_at_fortified_site: false,
        phase: PvpCombatPhase::Melee,
        sub_phase: PvpSubPhase::Block,
        current_attacker_id: Some(state.players[0].id.clone()),
        defender_attendance: Some(PvpDefenderAttendance::Full),
        consecutive_passes: 0,
        pre_attendance_plunder_checked: true,
        pending_attack: None,
        swiftness_removed: false,
        current_attack_unit_ids: Vec::new(),
        current_attack_unit_pools: Default::default(),
        current_block_unit_ids: Vec::new(),
        current_attack_mana_spent: 0,
        last_block_reduced_to_zero_by: None,
        blocked_units_by_player: Default::default(),
        blocked_enemy_counts_by_player: Default::default(),
        possessed_attacks: Default::default(),
        deferred_melee_attacks: Default::default(),
        wounds_to_hand_by_player: Default::default(),
        non_enemy_wounds_to_hand_pre_attack: Default::default(),
    }));
    apply_action(
        &mut state,
        &mut undo,
        1,
        &LegalAction::ActivateUnit {
            unit_instance_id: UnitInstanceId::from(UNIT_MONKS_ID),
            ability_index: 3,
        },
    );
    assert_eq!(count_wounds_in_hand(&state, 1), 1);
}

#[test]
fn mana_curse_2v2_teammate_multiple_curses_veil_cloak_and_knockout() {
    // 2v2: P0 curses Red (hits teammate P1), P2 curses Blue (also hits P1).
    let mut state = setup_4p_teams_day();
    let mut undo = UndoStack::new();
    push_curse_mod(&mut state, 0, BasicManaColor::Red, DIE_RED);
    push_curse_mod(&mut state, 2, BasicManaColor::Blue, DIE_BLUE);

    state.current_player_index = 1;
    let p1_id = state.players[1].id.clone();
    state.players[1].hand = vec![
        CardId::from(CARD_CRYSTALLIZE),
        CardId::from(CARD_CRYSTALLIZE),
        CardId::from(CARD_SWIFTNESS),
    ];
    state.players[1].pure_mana = vec![mana_token(ManaColor::Red)];

    // Combat with Veil of Mist (WOUND_IMMUNITY_ACTIVE) and at hand_limit - 1 wounds.
    enter_dummy_combat(&mut state, 1);
    let hand_limit = mk_engine::combat_resolution::printed_hand_limit(&state.players[1]);
    state.players[1]
        .flags
        .insert(PlayerFlags::WOUND_IMMUNITY_ACTIVE);
    if let Some(combat) = state.combat.as_deref_mut() {
        combat
            .wounds_to_hand_by_player
            .insert(p1_id.clone(), hand_limit - 1);
    }

    // Spending cursed Red bypasses Veil of Mist, triggers Knockout, discards non-wounds.
    apply_action(
        &mut state,
        &mut undo,
        1,
        &play_basic(0, CARD_CRYSTALLIZE),
    );
    assert!(state.players[1]
        .flags
        .contains(PlayerFlags::WOUND_IMMUNITY_ACTIVE));
    assert!(state.players[1].flags.contains(PlayerFlags::KNOCKED_OUT));
    assert_eq!(count_wounds_in_hand(&state, 1), 1);
    assert_eq!(
        state.combat.as_ref().unwrap().wounds_to_hand_by_player[&p1_id],
        hand_limit
    );
    assert!(state.players[1]
        .hand
        .iter()
        .all(|c| c.as_str() == CARD_WOUND));

    // Spending cursed Blue triggers the second curse (total 2 wounds in hand).
    state.players[1].pure_mana = vec![mana_token(ManaColor::Blue)];
    state.players[1].hand.push(CardId::from(CARD_CRYSTALLIZE));
    let cryst_idx = state.players[1]
        .hand
        .iter()
        .position(|c| c.as_str() == CARD_CRYSTALLIZE)
        .unwrap();
    apply_action(
        &mut state,
        &mut undo,
        1,
        &play_basic(cryst_idx, CARD_CRYSTALLIZE),
    );
    assert_eq!(count_wounds_in_hand(&state, 1), 2);

    // Cloak of Shielding (IgnoreNextWound) absorbs combat-time Mana Curse wound
    // while still counting as that turn's curse trigger.
    let mut state = setup_2p_day();
    let mut undo = UndoStack::new();
    push_curse_mod(&mut state, 0, BasicManaColor::Red, DIE_RED);
    state.current_player_index = 1;
    enter_dummy_combat(&mut state, 1);
    let p1_id = state.players[1].id.clone();
    state.active_modifiers.push(ActiveModifier {
        id: ModifierId::from(CLOAK_MOD_ID),
        source: ModifierSource::Card {
            card_id: CardId::from(CARD_MARCH),
            player_id: p1_id.clone(),
        },
        duration: ModifierDuration::Combat,
        scope: ModifierScope::SelfScope,
        effect: ModifierEffect::IgnoreNextWound,
        created_at_round: 1,
        created_by_player_id: p1_id,
    });
    state.players[1].pure_mana = vec![mana_token(ManaColor::Red), mana_token(ManaColor::Red)];
    state.players[1].hand = vec![
        CardId::from(CARD_CRYSTALLIZE),
        CardId::from(CARD_CRYSTALLIZE),
    ];
    apply_action(
        &mut state,
        &mut undo,
        1,
        &play_basic(0, CARD_CRYSTALLIZE),
    );
    assert_eq!(count_wounds_in_hand(&state, 1), 0);
    assert!(!state
        .active_modifiers
        .iter()
        .any(|m| matches!(m.effect, ModifierEffect::IgnoreNextWound)));
    // Second Red spend in the same turn still triggers 0 wounds because the curse was already consumed.
    apply_action(
        &mut state,
        &mut undo,
        1,
        &play_basic(0, CARD_CRYSTALLIZE),
    );
    assert_eq!(count_wounds_in_hand(&state, 1), 0);
}

#[test]
fn mana_curse_polarization_triggers_only_on_final_spent_color() {
    // Red -> Blue via Polarization under Red curse: 0 wounds on convert, 0 wounds on spending Blue.
    let mut state = setup_2p_day();
    let mut undo = UndoStack::new();
    push_curse_mod(&mut state, 0, BasicManaColor::Red, DIE_RED);
    state.current_player_index = 1;
    state.players[1].skills = vec![SkillId::from(SKILL_ARYTHEA_POLARIZATION)];
    state.players[1].pure_mana = vec![mana_token(ManaColor::Red)];
    state.players[1].hand = vec![CardId::from(CARD_CRYSTALLIZE)];
    apply_action(
        &mut state,
        &mut undo,
        1,
        &LegalAction::UseSkill {
            skill_id: SkillId::from(SKILL_ARYTHEA_POLARIZATION),
        },
    );
    assert_eq!(count_wounds_in_hand(&state, 1), 0);
    assert_eq!(state.players[1].pure_mana[0].color, ManaColor::Blue);
    apply_action(
        &mut state,
        &mut undo,
        1,
        &play_basic(0, CARD_CRYSTALLIZE),
    );
    assert_eq!(count_wounds_in_hand(&state, 1), 0);

    // Blue -> Red via Polarization under Red curse: 0 wounds on convert, 1 wound on spending Red.
    let mut state = setup_2p_day();
    let mut undo = UndoStack::new();
    push_curse_mod(&mut state, 0, BasicManaColor::Red, DIE_RED);
    state.current_player_index = 1;
    state.players[1].skills = vec![SkillId::from(SKILL_ARYTHEA_POLARIZATION)];
    state.players[1].pure_mana = vec![mana_token(ManaColor::Blue)];
    state.players[1].hand = vec![CardId::from(CARD_CRYSTALLIZE)];
    apply_action(
        &mut state,
        &mut undo,
        1,
        &LegalAction::UseSkill {
            skill_id: SkillId::from(SKILL_ARYTHEA_POLARIZATION),
        },
    );
    assert_eq!(count_wounds_in_hand(&state, 1), 0);
    assert_eq!(state.players[1].pure_mana[0].color, ManaColor::Red);
    apply_action(
        &mut state,
        &mut undo,
        1,
        &play_basic(0, CARD_CRYSTALLIZE),
    );
    assert_eq!(count_wounds_in_hand(&state, 1), 1);
}

#[test]
fn mana_curse_undo_rolls_back_wound_and_checkpoints_on_knockout_or_rush_draw() {
    // 1. Reversible spend with no Knockout/Rush draw rolls back both wound and curse tracking.
    let mut state = setup_2p_day();
    let mut undo = UndoStack::new();
    push_curse_mod(&mut state, 0, BasicManaColor::Red, DIE_RED);
    state.current_player_index = 1;
    state.players[1].pure_mana = vec![mana_token(ManaColor::Red)];
    state.players[1].hand = vec![CardId::from(CARD_CRYSTALLIZE)];
    apply_action(&mut state, &mut undo, 1, &play_basic(0, CARD_CRYSTALLIZE));
    assert_eq!(count_wounds_in_hand(&state, 1), 1);
    assert!(undo.can_undo());
    apply_action(&mut state, &mut undo, 1, &LegalAction::Undo);
    assert_eq!(count_wounds_in_hand(&state, 1), 0);
    assert!(state.active_modifiers.iter().all(|m| match &m.effect {
        ModifierEffect::ManaCurse {
            wounded_player_ids_this_turn,
            ..
        } => wounded_player_ids_this_turn.is_empty(),
        _ => true,
    }));

    // 2. Mana Curse triggered via ActivateUnit causing Knockout checkpoints undo.
    let mut state = setup_2p_day();
    let mut undo = UndoStack::new();
    push_curse_mod(&mut state, 0, BasicManaColor::Red, DIE_RED);
    state.current_player_index = 1;
    let p1_id = state.players[1].id.clone();
    state.players[1].crystals.red = 1;
    state.players[1].units.push(red_cape_monks());
    enter_dummy_combat(&mut state, 1);
    let hand_limit = mk_engine::combat_resolution::printed_hand_limit(&state.players[1]);
    if let Some(combat) = state.combat.as_deref_mut() {
        combat
            .wounds_to_hand_by_player
            .insert(p1_id, hand_limit - 1);
    }
    apply_action(
        &mut state,
        &mut undo,
        1,
        &LegalAction::ActivateUnit {
            unit_instance_id: UnitInstanceId::from(UNIT_MONKS_ID),
            ability_index: 3,
        },
    );
    assert!(state.players[1].flags.contains(PlayerFlags::KNOCKED_OUT));
    assert!(!undo.can_undo());

    // 3. Mana Curse triggered via ActivateUnit causing Rush of Adrenaline draw checkpoints undo.
    let mut state = setup_2p_day();
    let mut undo = UndoStack::new();
    push_curse_mod(&mut state, 0, BasicManaColor::Red, DIE_RED);
    state.current_player_index = 1;
    let p1_id = state.players[1].id.clone();
    state.players[1].crystals.red = 1;
    state.players[1].units.push(red_cape_monks());
    state.players[1].deck = vec![CardId::from(CARD_MARCH), CardId::from(CARD_SWIFTNESS)];
    mk_engine::modifiers::push_modifier(
        &mut state,
        1,
        "rush_test",
        ModifierSource::Card {
            card_id: CardId::from(CARD_RUSH_OF_ADRENALINE),
            player_id: p1_id,
        },
        ModifierDuration::Turn,
        ModifierScope::SelfScope,
        ModifierEffect::RushOfAdrenalineActive {
            mode: mk_types::modifier::RushOfAdrenalineMode::Basic,
            remaining_draws: 2,
            thrown_first_wound: false,
        },
    );
    enter_dummy_combat(&mut state, 1);
    apply_action(
        &mut state,
        &mut undo,
        1,
        &LegalAction::ActivateUnit {
            unit_instance_id: UnitInstanceId::from(UNIT_MONKS_ID),
            ability_index: 3,
        },
    );
    assert_eq!(state.players[1].deck.len(), 1);
    assert!(!undo.can_undo());
}

fn push_rule_override_mod(state: &mut GameState, player_idx: usize, id: &str, rule: RuleOverride) {
    let player_id = state.players[player_idx].id.clone();
    state.active_modifiers.push(ActiveModifier {
        id: ModifierId::from(id),
        source: ModifierSource::Card {
            card_id: CardId::from(CARD_MANA_STORM),
            player_id: player_id.clone(),
        },
        duration: ModifierDuration::Turn,
        scope: ModifierScope::SelfScope,
        effect: ModifierEffect::RuleOverride { rule },
        created_at_round: state.round,
        created_by_player_id: player_id,
    });
}

fn push_black_wild_mod(state: &mut GameState, player_idx: usize) {
    push_rule_override_mod(state, player_idx, MOD_BLACK_WILD, RuleOverride::BlackAsAnyColor);
}

fn is_curse_triggered(state: &GameState, color: BasicManaColor, player_idx: usize) -> bool {
    let player_id = &state.players[player_idx].id;
    state.active_modifiers.iter().any(|m| match &m.effect {
        ModifierEffect::ManaCurse {
            color: curse_color,
            wounded_player_ids_this_turn,
            ..
        } => *curse_color == color && wounded_player_ids_this_turn.contains(player_id),
        _ => false,
    })
}

fn wound_taken_count(events: &[GameEvent], state: &GameState, player_idx: usize) -> usize {
    let player_id = &state.players[player_idx].id;
    events
        .iter()
        .filter(|e| matches!(e, GameEvent::WoundTaken { player_id: id } if id == player_id))
        .count()
}

#[test]
fn mana_curse_black_as_any_color_triggers_on_powered_basic_card() {
    // (a) Night direct play: powered March (Green) with Black Source die.
    let mut state = setup_2p_day();
    state.time_of_day = TimeOfDay::Night;
    let mut undo = UndoStack::new();
    cast_mana_curse(&mut state, &mut undo, 0, DIE_GREEN, ManaColor::Green, 0);
    state.current_player_index = 1;
    state.source.dice = vec![source_die(DIE_BLACK, ManaColor::Black)];
    state.players[1].hand = vec![CardId::from(CARD_MARCH)];
    state.players[1].pure_mana.clear();
    state.players[1].crystals = Crystals::default();
    push_black_wild_mod(&mut state, 1);

    let events = apply_action(
        &mut state,
        &mut undo,
        1,
        &play_powered(0, CARD_MARCH, Some(BasicManaColor::Green)),
    );
    assert_eq!(state.players[1].move_points, 4);
    assert_eq!(
        state.players[1].used_die_ids,
        vec![SourceDieId::from(DIE_BLACK)]
    );
    assert_eq!(count_wounds_in_hand(&state, 1), 1);
    assert_eq!(wound_taken_count(&events, &state, 1), 1);
    assert!(is_curse_triggered(&state, BasicManaColor::Green, 1));

    // (b) Night ManaSourceSelect: choose Black Source die over Green token for powered March.
    let mut state = setup_2p_day();
    state.time_of_day = TimeOfDay::Night;
    let mut undo = UndoStack::new();
    push_curse_mod(&mut state, 0, BasicManaColor::Green, DIE_GREEN);
    state.current_player_index = 1;
    state.source.dice = vec![source_die(DIE_BLACK, ManaColor::Black)];
    state.players[1].hand = vec![CardId::from(CARD_MARCH)];
    state.players[1].pure_mana = vec![mana_token(ManaColor::Green)];
    state.players[1].crystals = Crystals::default();
    push_black_wild_mod(&mut state, 1);

    apply_action(
        &mut state,
        &mut undo,
        1,
        &play_powered(0, CARD_MARCH, Some(BasicManaColor::Green)),
    );
    let black_idx = match &state.players[1].pending.active {
        Some(ActivePending::Choice(choice)) => match &choice.resolution {
            ChoiceResolution::ManaSourceSelect { payments, .. } => payments
                .iter()
                .position(|p| p.colored_source().color() == ManaColor::Black)
                .expect("Black die payment must be offered"),
            other => panic!("expected ManaSourceSelect, got {other:?}"),
        },
        other => panic!("expected pending ManaSourceSelect, got {other:?}"),
    };
    let events = apply_action(
        &mut state,
        &mut undo,
        1,
        &LegalAction::ResolveChoice {
            choice_index: black_idx,
        },
    );
    assert_eq!(state.players[1].move_points, 4);
    assert_eq!(
        state.players[1].used_die_ids,
        vec![SourceDieId::from(DIE_BLACK)]
    );
    assert_eq!(state.players[1].pure_mana.len(), 1);
    assert_eq!(state.players[1].pure_mana[0].color, ManaColor::Green);
    assert_eq!(count_wounds_in_hand(&state, 1), 1);
    assert_eq!(wound_taken_count(&events, &state, 1), 1);
    assert!(is_curse_triggered(&state, BasicManaColor::Green, 1));

    // (c) Day: depleted Black Source die under BlackAsAnyColor still triggers Green ManaCurse.
    let mut state = setup_2p_day();
    let mut undo = UndoStack::new();
    push_curse_mod(&mut state, 0, BasicManaColor::Green, DIE_GREEN);
    state.current_player_index = 1;
    let mut depleted_black = source_die(DIE_BLACK, ManaColor::Black);
    depleted_black.is_depleted = true;
    state.source.dice = vec![depleted_black];
    state.players[1].hand = vec![CardId::from(CARD_MARCH)];
    state.players[1].pure_mana.clear();
    state.players[1].crystals = Crystals::default();
    push_black_wild_mod(&mut state, 1);

    let events = apply_action(
        &mut state,
        &mut undo,
        1,
        &play_powered(0, CARD_MARCH, Some(BasicManaColor::Green)),
    );
    assert_eq!(state.players[1].move_points, 4);
    assert_eq!(
        state.players[1].used_die_ids,
        vec![SourceDieId::from(DIE_BLACK)]
    );
    assert_eq!(count_wounds_in_hand(&state, 1), 1);
    assert_eq!(wound_taken_count(&events, &state, 1), 1);
    assert!(is_curse_triggered(&state, BasicManaColor::Green, 1));

    // (d) PoweredBy::Either (Rush of Adrenaline) paid as Green with Black Source die
    // triggers Green curse and NOT Red curse.
    let mut state = setup_2p_day();
    state.time_of_day = TimeOfDay::Night;
    let mut undo = UndoStack::new();
    push_curse_mod(&mut state, 0, BasicManaColor::Green, DIE_GREEN);
    push_curse_mod(&mut state, 0, BasicManaColor::Red, DIE_RED);
    state.current_player_index = 1;
    state.source.dice = vec![source_die(DIE_BLACK, ManaColor::Black)];
    state.players[1].hand = vec![CardId::from(CARD_RUSH_OF_ADRENALINE)];
    state.players[1].pure_mana.clear();
    state.players[1].crystals = Crystals::default();
    push_black_wild_mod(&mut state, 1);

    apply_action(
        &mut state,
        &mut undo,
        1,
        &play_powered(0, CARD_RUSH_OF_ADRENALINE, Some(BasicManaColor::Green)),
    );
    assert_eq!(state.players[1].wounds_received_this_turn.hand, 1);
    assert_eq!(count_wounds_in_hand(&state, 1), 0);
    assert!(state.players[1]
        .removed_cards
        .iter()
        .any(|c| c.as_str() == CARD_WOUND));
    assert!(is_curse_triggered(&state, BasicManaColor::Green, 1));
    assert!(!is_curse_triggered(&state, BasicManaColor::Red, 1));
}

#[test]
fn mana_curse_black_as_any_color_strong_spell_only_attributes_colored_slot() {
    // (a) Fireball powered (Red + Black) paid with two Black Source dice:
    // slot 0 triggers Red curse once; slot 1 does NOT trigger Green curse.
    // Firestorm itself adds 1 Wound, so total wounds taken = 2 (1 curse + 1 Firestorm).
    let mut state = setup_2p_day();
    state.time_of_day = TimeOfDay::Night;
    let mut undo = UndoStack::new();
    push_curse_mod(&mut state, 0, BasicManaColor::Red, DIE_RED);
    push_curse_mod(&mut state, 0, BasicManaColor::Green, DIE_GREEN);
    state.current_player_index = 1;
    state.source.dice = vec![
        source_die(DIE_BLACK, ManaColor::Black),
        source_die(DIE_BLACK_2, ManaColor::Black),
    ];
    state.players[1].hand = vec![CardId::from(CARD_FIREBALL)];
    state.players[1].pure_mana.clear();
    state.players[1].crystals = Crystals::default();
    push_black_wild_mod(&mut state, 1);
    push_rule_override_mod(&mut state, 1, MOD_EXTRA_DIE, RuleOverride::ExtraSourceDie);
    enter_dummy_combat(&mut state, 1);
    if let Some(combat) = state.combat.as_deref_mut() {
        combat.phase = CombatPhase::Attack;
    }

    apply_action(
        &mut state,
        &mut undo,
        1,
        &play_powered(0, CARD_FIREBALL, Some(BasicManaColor::Red)),
    );
    let pair_idx = match &state.players[1].pending.active {
        Some(ActivePending::Choice(choice)) => match &choice.resolution {
            ChoiceResolution::ManaSourceSelect { payments, .. } => payments
                .iter()
                .position(|p| {
                    matches!(
                        p,
                        CardManaPayment::WithBlack { colored, black }
                            if colored.color() == ManaColor::Black
                                && black.color() == ManaColor::Black
                    )
                })
                .expect("two-Black-die WithBlack payment must be offered"),
            other => panic!("expected ManaSourceSelect, got {other:?}"),
        },
        other => panic!("expected pending ManaSourceSelect, got {other:?}"),
    };
    let events = apply_action(
        &mut state,
        &mut undo,
        1,
        &LegalAction::ResolveChoice {
            choice_index: pair_idx,
        },
    );
    assert_eq!(state.players[1].used_die_ids.len(), 2);
    assert_eq!(count_wounds_in_hand(&state, 1), 2);
    assert_eq!(wound_taken_count(&events, &state, 1), 2);
    assert!(is_curse_triggered(&state, BasicManaColor::Red, 1));
    assert!(!is_curse_triggered(&state, BasicManaColor::Green, 1));

    // (b) Fireball powered (Red + Black) paid with Red crystal + Black Source die
    // under BlackAsAnyColor: triggers Red curse once and NOT Green curse.
    let mut state = setup_2p_day();
    state.time_of_day = TimeOfDay::Night;
    let mut undo = UndoStack::new();
    push_curse_mod(&mut state, 0, BasicManaColor::Red, DIE_RED);
    push_curse_mod(&mut state, 0, BasicManaColor::Green, DIE_GREEN);
    state.current_player_index = 1;
    state.source.dice = vec![source_die(DIE_BLACK, ManaColor::Black)];
    state.players[1].hand = vec![CardId::from(CARD_FIREBALL)];
    state.players[1].pure_mana.clear();
    state.players[1].crystals = Crystals {
        red: 1,
        ..Crystals::default()
    };
    push_black_wild_mod(&mut state, 1);
    enter_dummy_combat(&mut state, 1);
    if let Some(combat) = state.combat.as_deref_mut() {
        combat.phase = CombatPhase::Attack;
    }

    let events = apply_action(
        &mut state,
        &mut undo,
        1,
        &play_powered(0, CARD_FIREBALL, Some(BasicManaColor::Red)),
    );
    assert_eq!(state.players[1].crystals.red, 0);
    assert_eq!(
        state.players[1].used_die_ids,
        vec![SourceDieId::from(DIE_BLACK)]
    );
    assert_eq!(count_wounds_in_hand(&state, 1), 2);
    assert_eq!(wound_taken_count(&events, &state, 1), 2);
    assert!(is_curse_triggered(&state, BasicManaColor::Red, 1));
    assert!(!is_curse_triggered(&state, BasicManaColor::Green, 1));
}
