//! Integration tests for Shades of Tezla Location Tile: Necropolis (#522).

use mk_data::cards::{
    CARD_AMULET_OF_THE_SUN, CARD_ENDLESS_GEM_POUCH, CARD_FIREBALL, CARD_MARCH, CARD_RAGE,
    CARD_WOUND,
};
use mk_data::skills::{SKILL_ARYTHEA_DARK_PATHS, SKILL_ARYTHEA_POLARIZATION, SKILL_KRANG_REGENERATE};
use mk_data::tactics::TACTIC_EARLY_BIRD;
use mk_data::units::UNIT_FIRE_MAGES;
use mk_engine::action_pipeline::apply_legal_action;
use mk_engine::end_turn::EndTurnResult;
use mk_engine::legal_actions::enumerate_legal_actions_with_undo;
use mk_engine::movement::place_overlay_tile;
use mk_engine::setup::{create_solo_game, create_two_player_game};
use mk_engine::undo::UndoStack;
use mk_types::enums::{
    CombatPhase, GamePhase, Hero, ManaColor, OverlayTileType, RoundPhase, SiteType, Terrain,
    TimeOfDay, UnitState,
};
use mk_types::hex::HexCoord;
use mk_types::ids::{CardId, ModifierId, SkillId, SourceDieId, TacticId, UnitId, UnitInstanceId};
use mk_types::legal_action::LegalAction;
use mk_types::modifier::{ActiveModifier, ModifierDuration, ModifierEffect, ModifierScope, ModifierSource, RuleOverride};
use mk_types::pending::{ActivePending, ChoiceResolution, PolarizationSourceType, RegenerateManaSource};
use mk_types::state::{
    CombatState, GameState, ManaToken, ManaTokenSource, PlayerFlags, PlayerUnit, SourceDie,
};

const GOLD_DIE: &str = "die_gold";
const BLACK_DIE: &str = "die_black";
const UNIT_INSTANCE_FM: &str = "unit_fm_0";

fn source_die(id: &str, color: ManaColor, is_depleted: bool) -> SourceDie {
    SourceDie {
        id: SourceDieId::from(id),
        color,
        is_depleted,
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

fn find_plains_hex(state: &GameState, exclude: Option<HexCoord>) -> HexCoord {
    state
        .map
        .hexes
        .values()
        .find(|h| {
            h.terrain == Terrain::Plains
                && h.site.is_none()
                && h.enemies.is_empty()
                && h.rampaging_enemies.is_empty()
                && exclude != Some(h.coord)
        })
        .expect("should find an empty plains hex")
        .coord
}

fn find_adjacent_hex_pair(state: &GameState) -> (HexCoord, HexCoord) {
    for hex in state.map.hexes.values() {
        if hex.site.is_some() || !hex.enemies.is_empty() || !hex.rampaging_enemies.is_empty() {
            continue;
        }
        if hex.terrain != Terrain::Plains {
            continue;
        }
        for neighbor in hex.coord.neighbors() {
            if let Some(n) = state.map.hexes.get(&neighbor.key()) {
                if n.site.is_none() && n.enemies.is_empty() && n.rampaging_enemies.is_empty() {
                    return (hex.coord, neighbor);
                }
            }
        }
    }
    panic!("expected a plains hex adjacent to another empty hex on starting tile");
}

fn setup_solo_day(hero: Hero) -> (GameState, HexCoord, UndoStack) {
    let mut state = create_solo_game(42, hero);
    state.phase = GamePhase::Round;
    state.round_phase = RoundPhase::PlayerTurns;
    state.time_of_day = TimeOfDay::Day;
    state.source.dice.clear();
    let necro = find_plains_hex(&state, None);
    place_overlay_tile(&mut state, OverlayTileType::Necropolis, necro).unwrap();
    state.players[0].position = Some(necro);
    state.players[0].hand.clear();
    state.players[0].pure_mana.clear();
    state.players[0].crystals = Default::default();
    (state, necro, UndoStack::new())
}

fn apply(state: &mut GameState, undo: &mut UndoStack, player_idx: usize, action: &LegalAction) {
    let epoch = state.action_epoch;
    apply_legal_action(state, undo, player_idx, action, epoch)
        .unwrap_or_else(|e| panic!("action {action:?} failed: {e:?}"));
}

fn find_play_powered(state: &GameState, player_idx: usize, card_id: &str) -> Option<LegalAction> {
    let undo = UndoStack::new();
    enumerate_legal_actions_with_undo(state, player_idx, &undo)
        .actions
        .into_iter()
        .find(|a| matches!(a, LegalAction::PlayCardPowered { card_id: cid, .. } if cid.as_str() == card_id))
}

fn find_activate_unit(
    state: &GameState,
    player_idx: usize,
    unit_instance_id: &str,
    ability_index: usize,
) -> Option<LegalAction> {
    let undo = UndoStack::new();
    enumerate_legal_actions_with_undo(state, player_idx, &undo)
        .actions
        .into_iter()
        .find(|a| {
            matches!(
                a,
                LegalAction::ActivateUnit {
                    unit_instance_id: uid,
                    ability_index: idx,
                } if uid.as_str() == unit_instance_id && *idx == ability_index
            )
        })
}

fn add_fire_mages(state: &mut GameState, player_idx: usize) {
    state.players[player_idx].units.push(PlayerUnit {
        instance_id: UnitInstanceId::from(UNIT_INSTANCE_FM),
        unit_id: UnitId::from(UNIT_FIRE_MAGES),
        level: 3,
        state: UnitState::Ready,
        wounded: false,
        poisoned: false,
        used_resistance_this_combat: false,
        used_ability_indices: Vec::new(),
        mana_token: None,
    });
}

#[test]
fn necropolis_day_blocks_gold_and_allows_black_die_isolated_per_player() {
    let mut state = create_two_player_game(42, Hero::Arythea, Hero::Tovak);
    state.phase = GamePhase::Round;
    state.round_phase = RoundPhase::PlayerTurns;
    state.time_of_day = TimeOfDay::Day;

    let necro = find_plains_hex(&state, None);
    let outside = find_plains_hex(&state, Some(necro));
    place_overlay_tile(&mut state, OverlayTileType::Necropolis, necro).unwrap();

    state.players[0].position = Some(necro);
    state.players[1].position = Some(outside);

    // Shared Day Source marks Gold undepleted and Black depleted.
    state.source.dice = vec![
        source_die(GOLD_DIE, ManaColor::Gold, false),
        source_die(BLACK_DIE, ManaColor::Black, true),
    ];

    // Both players hold Fireball, Rage, and a Red crystal (no extra tokens).
    for player in &mut state.players {
        player.hand = vec![CardId::from(CARD_FIREBALL), CardId::from(CARD_RAGE)];
        player.pure_mana.clear();
        player.crystals = Default::default();
        player.crystals.red = 1;
    }

    // Player 0 (in Necropolis during Day, non-dungeon combat so night_mana_rules == false):
    state.combat = Some(Box::new(CombatState {
        phase: CombatPhase::RangedSiege,
        night_mana_rules: false,
        units_allowed: true,
        ..CombatState::default()
    }));
    state.players[0].crystals.red = 0;
    state.players[0].pure_mana.push(mana_token(ManaColor::Gold));
    assert!(
        find_play_powered(&state, 0, CARD_RAGE).is_none(),
        "Necropolis player during Day cannot power Rage with Gold token or undepleted Gold die"
    );
    state.players[0].pure_mana.clear();

    // Also verify Fire Mages Fire Attack cannot be paid with undepleted Gold Source die.
    add_fire_mages(&mut state, 0);
    state.combat.as_mut().unwrap().phase = CombatPhase::Attack;
    assert!(
        find_activate_unit(&state, 0, UNIT_INSTANCE_FM, 1).is_none(),
        "Necropolis player during Day cannot pay Fire Mages with undepleted Gold Source die"
    );

    // Verify strong Fireball in non-dungeon Ranged/Siege combat uses Black Source die!
    state.combat.as_mut().unwrap().phase = CombatPhase::RangedSiege;
    state.players[0].crystals.red = 1;
    let fireball_p0 = find_play_powered(&state, 0, CARD_FIREBALL)
        .expect("Necropolis player during Day should cast strong Fireball using Black Source die");
    let mut undo = UndoStack::new();
    apply(&mut state, &mut undo, 0, &fireball_p0);
    assert_eq!(
        state.players[0].used_die_ids,
        vec![SourceDieId::from(BLACK_DIE)]
    );

    // Shared Source depletion flags remain governed by global Day clock.
    assert!(!state.source.dice[0].is_depleted, "Gold die remains undepleted globally");
    assert!(state.source.dice[1].is_depleted, "Black die remains depleted globally");

    // Reset Black die availability and verify Player 1 (outside Necropolis during Day)
    // still uses normal Day rules: Gold die powers Rage, Black die CANNOT power strong Fireball.
    state.source.dice[1].taken_by_player_id = None;
    state.current_player_index = 1;
    assert!(
        find_play_powered(&state, 1, CARD_FIREBALL).is_none(),
        "Player outside Necropolis during Day cannot use Black Source die for strong Fireball"
    );
    state.combat.as_mut().unwrap().phase = CombatPhase::Attack;
    state.players[1].crystals.red = 0;
    let rage_p1 = find_play_powered(&state, 1, CARD_RAGE)
        .expect("Player outside Necropolis during Day can still power Rage with Gold Source die");
    apply(&mut state, &mut undo, 1, &rage_p1);
    assert_eq!(
        state.players[1].used_die_ids,
        vec![SourceDieId::from(GOLD_DIE)]
    );
}

#[test]
fn necropolis_day_allow_gold_at_night_restores_gold_tokens_and_dice() {
    let (mut state, _necro, mut undo) = setup_solo_day(Hero::Tovak);
    state.players[0].hand = vec![
        CardId::from(CARD_AMULET_OF_THE_SUN),
        CardId::from(CARD_MARCH),
    ];
    state.source.dice = vec![source_die(GOLD_DIE, ManaColor::Gold, false)];

    // Before Amulet of the Sun, Gold die cannot power March in Necropolis during Day.
    assert!(find_play_powered(&state, 0, CARD_MARCH).is_none());

    // Play Amulet of the Sun basic (grants 1 Gold token + AllowGoldAtNight).
    let amulet = enumerate_legal_actions_with_undo(&state, 0, &undo)
        .actions
        .into_iter()
        .find(|a| matches!(a, LegalAction::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_AMULET_OF_THE_SUN))
        .expect("Amulet of the Sun basic should be legal");
    apply(&mut state, &mut undo, 0, &amulet);
    assert_eq!(state.players[0].pure_mana.len(), 1);
    assert_eq!(state.players[0].pure_mana[0].color, ManaColor::Gold);

    // Gold token now powers March (check token independently by temporarily clearing source dice).
    let saved_dice = std::mem::take(&mut state.source.dice);
    let march_token = find_play_powered(&state, 0, CARD_MARCH)
        .expect("AllowGoldAtNight should allow Gold token in Necropolis during Day");
    apply(&mut state, &mut undo, 0, &march_token);
    assert!(state.players[0].pure_mana.is_empty());

    // Undepleted Gold Source die also works under AllowGoldAtNight.
    state.source.dice = saved_dice;
    state.players[0].hand.push(CardId::from(CARD_MARCH));
    let march_die = find_play_powered(&state, 0, CARD_MARCH)
        .expect("AllowGoldAtNight should allow Gold Source die in Necropolis during Day");
    apply(&mut state, &mut undo, 0, &march_die);
    assert_eq!(
        state.players[0].used_die_ids,
        vec![SourceDieId::from(GOLD_DIE)]
    );
}

#[test]
fn necropolis_day_regenerate_blocks_gold_and_allows_black() {
    let (mut state, _necro, mut undo) = setup_solo_day(Hero::Krang);
    state.players[0].skills.push(SkillId::from(SKILL_KRANG_REGENERATE));
    state.players[0].hand.push(CardId::from(CARD_WOUND));
    state.players[0].pure_mana.push(mana_token(ManaColor::Gold));
    state.source.dice = vec![
        source_die(GOLD_DIE, ManaColor::Gold, false),
        source_die(BLACK_DIE, ManaColor::Black, true),
        source_die("die_red", ManaColor::Red, false),
    ];

    let action = LegalAction::UseSkill {
        skill_id: SkillId::from(SKILL_KRANG_REGENERATE),
    };
    apply(&mut state, &mut undo, 0, &action);

    let Some(ActivePending::Choice(choice)) = &state.players[0].pending.active else {
        panic!("expected RegenerateMana choice");
    };
    let ChoiceResolution::RegenerateMana { sources, .. } = &choice.resolution else {
        panic!("expected RegenerateMana resolution");
    };
    assert!(
        !sources.contains(&RegenerateManaSource::Token(ManaColor::Gold)),
        "Gold token must be blocked in Necropolis during Day"
    );
    assert!(
        !sources.contains(&RegenerateManaSource::SourceDie(ManaColor::Gold)),
        "undepleted Gold Source die must be blocked in Necropolis during Day"
    );
    assert!(
        sources.contains(&RegenerateManaSource::SourceDie(ManaColor::Black)),
        "depleted-flag Black Source die must be allowed in Necropolis during Day"
    );
    assert!(sources.contains(&RegenerateManaSource::SourceDie(ManaColor::Red)));
}

#[test]
fn necropolis_day_is_night_or_underground_takes_night_branch() {
    // 1. Endless Gem Pouch powered grants Black mana instead of Gold.
    let (mut state, _necro, mut undo) = setup_solo_day(Hero::Arythea);
    state.players[0].hand = vec![CardId::from(CARD_ENDLESS_GEM_POUCH)];
    let pouch = find_play_powered(&state, 0, CARD_ENDLESS_GEM_POUCH)
        .expect("Endless Gem Pouch powered should be legal");
    apply(&mut state, &mut undo, 0, &pouch);
    assert!(
        state.players[0].pure_mana.iter().any(|t| t.color == ManaColor::Black),
        "Endless Gem Pouch powered should grant Black mana in Necropolis during Day"
    );
    assert!(
        !state.players[0].pure_mana.iter().any(|t| t.color == ManaColor::Gold),
        "Endless Gem Pouch powered must not grant Gold mana in Necropolis during Day"
    );

    // 2. Dark Paths grants Move 2 (Night branch) instead of Move 1 (Day branch).
    let (mut state, _necro, mut undo) = setup_solo_day(Hero::Arythea);
    state.players[0].skills.push(SkillId::from(SKILL_ARYTHEA_DARK_PATHS));
    apply(
        &mut state,
        &mut undo,
        0,
        &LegalAction::UseSkill {
            skill_id: SkillId::from(SKILL_ARYTHEA_DARK_PATHS),
        },
    );
    assert_eq!(
        state.players[0].move_points, 2,
        "Dark Paths should grant Move 2 in Necropolis during Day"
    );
}

#[test]
fn necropolis_day_polarization_treats_player_as_night_rules() {
    let (mut state, _necro, mut undo) = setup_solo_day(Hero::Arythea);
    state.players[0].skills.push(SkillId::from(SKILL_ARYTHEA_POLARIZATION));
    state.players[0].pure_mana = vec![mana_token(ManaColor::Gold), mana_token(ManaColor::Black)];
    state.source.dice = vec![
        source_die(GOLD_DIE, ManaColor::Gold, false),
        source_die(BLACK_DIE, ManaColor::Black, true),
    ];

    apply(
        &mut state,
        &mut undo,
        0,
        &LegalAction::UseSkill {
            skill_id: SkillId::from(SKILL_ARYTHEA_POLARIZATION),
        },
    );

    let Some(ActivePending::Choice(choice)) = &state.players[0].pending.active else {
        panic!("expected Polarization choice");
    };
    let ChoiceResolution::PolarizationConvert { options } = &choice.resolution else {
        panic!("expected PolarizationConvert resolution");
    };

    assert!(
        options.iter().any(|o| o.source_type == PolarizationSourceType::Token
            && o.source_color == ManaColor::Gold
            && o.target_color == ManaColor::Black),
        "Gold token -> Black should be offered in Necropolis during Day"
    );
    assert!(
        options.iter().any(|o| o.source_type == PolarizationSourceType::Die
            && o.source_color == ManaColor::Gold
            && o.target_color == ManaColor::Black),
        "Day Gold die -> Black should be offered under Necropolis night rules"
    );
    assert!(
        !options.iter().any(|o| o.source_color == ManaColor::Black),
        "Black token and Black die must not convert to basic under Necropolis night rules"
    );
}

#[test]
fn necropolis_day_mid_turn_entry_and_exit_toggle_night_rules() {
    let mut state = create_solo_game(42, Hero::Tovak);
    state.phase = GamePhase::Round;
    state.round_phase = RoundPhase::PlayerTurns;
    state.time_of_day = TimeOfDay::Day;
    state.source.dice.clear();

    let (plains, necro) = find_adjacent_hex_pair(&state);
    place_overlay_tile(&mut state, OverlayTileType::Necropolis, necro).unwrap();
    state.players[0].position = Some(plains);
    state.players[0].hand = vec![
        CardId::from(CARD_MARCH),
        CardId::from(CARD_MARCH),
        CardId::from(CARD_MARCH),
    ];
    state.players[0].pure_mana = vec![mana_token(ManaColor::Gold)];
    state.players[0].crystals = Default::default();
    let mut undo = UndoStack::new();

    // Outside Necropolis: Gold token powers March.
    assert!(find_play_powered(&state, 0, CARD_MARCH).is_some());

    // Enter Necropolis mid-turn (Move cost 2 via March basic).
    let march1 = enumerate_legal_actions_with_undo(&state, 0, &undo)
        .actions
        .into_iter()
        .find(|a| matches!(a, LegalAction::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_MARCH))
        .unwrap();
    apply(&mut state, &mut undo, 0, &march1);
    apply(&mut state, &mut undo, 0, &LegalAction::Move { target: necro, cost: 2 });
    assert_eq!(state.players[0].position, Some(necro));

    // Inside Necropolis: Gold token immediately blocked.
    assert!(
        find_play_powered(&state, 0, CARD_MARCH).is_none(),
        "Moving onto Necropolis during Day must immediately block Gold mana"
    );

    // Exit Necropolis mid-turn back to Plains.
    let march2 = enumerate_legal_actions_with_undo(&state, 0, &undo)
        .actions
        .into_iter()
        .find(|a| matches!(a, LegalAction::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_MARCH))
        .unwrap();
    apply(&mut state, &mut undo, 0, &march2);
    apply(&mut state, &mut undo, 0, &LegalAction::Move { target: plains, cost: 2 });
    assert_eq!(state.players[0].position, Some(plains));

    // Back outside Necropolis: Gold token immediately re-enabled.
    assert!(
        find_play_powered(&state, 0, CARD_MARCH).is_some(),
        "Moving off Necropolis during Day must immediately restore Day Gold usage"
    );
}

#[test]
fn necropolis_night_turn_start_grants_black_token_across_all_turn_starts() {
    // 1. Round-start Turn 1 after SelectTactic transitions to PlayerTurns at Night.
    let mut state = create_solo_game(42, Hero::Tovak);
    let necro = find_plains_hex(&state, None);
    place_overlay_tile(&mut state, OverlayTileType::Necropolis, necro).unwrap();
    state.players[0].position = Some(necro);
    state.players[0].pure_mana.clear();
    state.time_of_day = TimeOfDay::Night;
    state.round_phase = RoundPhase::TacticsSelection;
    state.available_tactics = vec![TacticId::from(TACTIC_EARLY_BIRD)];
    state.tactics_selection_order = vec![state.players[0].id.clone()];
    state.current_tactic_selector = Some(state.players[0].id.clone());
    let mut undo = UndoStack::new();
    apply(
        &mut state,
        &mut undo,
        0,
        &LegalAction::SelectTactic {
            tactic_id: TacticId::from(TACTIC_EARLY_BIRD),
        },
    );
    assert_eq!(state.round_phase, RoundPhase::PlayerTurns);
    assert_eq!(state.players[0].pure_mana.len(), 1);
    assert_eq!(state.players[0].pure_mana[0].color, ManaColor::Black);
    assert_eq!(state.players[0].pure_mana[0].source, ManaTokenSource::Effect);
    assert!(!state.players[0].pure_mana[0].cannot_power_spells);

    // 2. Round-start Turn 1 during Day grants 0 tokens.
    let mut day_state = create_solo_game(42, Hero::Tovak);
    let day_necro = find_plains_hex(&day_state, None);
    place_overlay_tile(&mut day_state, OverlayTileType::Necropolis, day_necro).unwrap();
    day_state.players[0].position = Some(day_necro);
    day_state.players[0].pure_mana.clear();
    day_state.time_of_day = TimeOfDay::Day;
    day_state.round_phase = RoundPhase::TacticsSelection;
    day_state.available_tactics = vec![TacticId::from(TACTIC_EARLY_BIRD)];
    day_state.tactics_selection_order = vec![day_state.players[0].id.clone()];
    day_state.current_tactic_selector = Some(day_state.players[0].id.clone());
    apply(
        &mut day_state,
        &mut UndoStack::new(),
        0,
        &LegalAction::SelectTactic {
            tactic_id: TacticId::from(TACTIC_EARLY_BIRD),
        },
    );
    assert!(day_state.players[0].pure_mana.is_empty());

    // 3. Normal turn advance at Night grants 1 token; skipped turn grants 0.
    let mut mp = create_two_player_game(42, Hero::Tovak, Hero::Arythea);
    mp.phase = GamePhase::Round;
    mp.round_phase = RoundPhase::PlayerTurns;
    mp.time_of_day = TimeOfDay::Night;
    let mp_necro = find_plains_hex(&mp, None);
    place_overlay_tile(&mut mp, OverlayTileType::Necropolis, mp_necro).unwrap();
    mp.players[1].position = Some(mp_necro);
    mp.players[1].pure_mana.clear();
    mp.players[0].flags.insert(PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN);
    mp.players[0].deck.push(CardId::from(CARD_MARCH));
    mp.players[1].deck.push(CardId::from(CARD_MARCH));
    let res = mk_engine::end_turn::end_turn(&mut mp, 0).unwrap();
    assert!(matches!(res, EndTurnResult::NextPlayer { next_player_idx: 1 }));
    assert_eq!(mp.players[1].pure_mana.len(), 1);
    assert_eq!(mp.players[1].pure_mana[0].color, ManaColor::Black);

    // Skipped player with ROUND_ORDER_TOKEN_FLIPPED receives 0 tokens.
    let mut skipped = create_two_player_game(42, Hero::Tovak, Hero::Arythea);
    skipped.phase = GamePhase::Round;
    skipped.round_phase = RoundPhase::PlayerTurns;
    skipped.time_of_day = TimeOfDay::Night;
    let s_necro = find_plains_hex(&skipped, None);
    place_overlay_tile(&mut skipped, OverlayTileType::Necropolis, s_necro).unwrap();
    skipped.players[1].position = Some(s_necro);
    skipped.players[1].pure_mana.clear();
    skipped.players[1].flags.insert(PlayerFlags::ROUND_ORDER_TOKEN_FLIPPED);
    skipped.players[0].flags.insert(PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN);
    skipped.players[0].deck.push(CardId::from(CARD_MARCH));
    let _ = mk_engine::end_turn::end_turn(&mut skipped, 0).unwrap();
    assert!(
        skipped.players[1].pure_mana.is_empty(),
        "Skipped turn must not grant Necropolis Black mana token"
    );

    // 4. Extra turn (The Right Moment) at Night grants 1 token.
    let mut extra = create_two_player_game(42, Hero::Tovak, Hero::Arythea);
    extra.phase = GamePhase::Round;
    extra.round_phase = RoundPhase::PlayerTurns;
    extra.time_of_day = TimeOfDay::Night;
    let e_necro = find_plains_hex(&extra, None);
    place_overlay_tile(&mut extra, OverlayTileType::Necropolis, e_necro).unwrap();
    extra.players[0].position = Some(e_necro);
    extra.players[0].pure_mana.clear();
    extra.players[0].tactic_state.extra_turn_pending = true;
    extra.players[0].flags.insert(PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN);
    extra.players[0].deck.push(CardId::from(CARD_MARCH));
    let res = mk_engine::end_turn::end_turn(&mut extra, 0).unwrap();
    assert!(matches!(res, EndTurnResult::NextPlayer { next_player_idx: 0 }));
    assert_eq!(extra.players[0].pure_mana.len(), 1);
    assert_eq!(extra.players[0].pure_mana[0].color, ManaColor::Black);

    // 5. Extra turn (Time Bending) at Night grants 1 token.
    let mut tb = create_two_player_game(42, Hero::Tovak, Hero::Arythea);
    tb.phase = GamePhase::Round;
    tb.round_phase = RoundPhase::PlayerTurns;
    tb.time_of_day = TimeOfDay::Night;
    let tb_necro = find_plains_hex(&tb, None);
    place_overlay_tile(&mut tb, OverlayTileType::Necropolis, tb_necro).unwrap();
    tb.players[0].position = Some(tb_necro);
    tb.players[0].pure_mana.clear();
    tb.players[0].flags.insert(PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN);
    tb.players[0].deck.push(CardId::from(CARD_MARCH));
    let p0_id = tb.players[0].id.clone();
    tb.active_modifiers.push(ActiveModifier {
        id: ModifierId::from("mod_tb"),
        source: ModifierSource::Card {
            card_id: CardId::from(mk_data::cards::CARD_SPACE_BENDING),
            player_id: p0_id.clone(),
        },
        duration: ModifierDuration::Turn,
        scope: ModifierScope::SelfScope,
        effect: ModifierEffect::RuleOverride {
            rule: RuleOverride::TimeBendingActive,
        },
        created_at_round: tb.round,
        created_by_player_id: p0_id,
    });
    let res = mk_engine::end_turn::end_turn(&mut tb, 0).unwrap();
    assert!(matches!(res, EndTurnResult::NextPlayer { next_player_idx: 0 }));
    assert_eq!(tb.players[0].pure_mana.len(), 1);
    assert_eq!(tb.players[0].pure_mana[0].color, ManaColor::Black);

    // Double-check effective site type on the overlay tile is Necropolis.
    assert_eq!(
        mk_engine::movement::get_effective_site_type(&tb, tb_necro),
        Some(SiteType::Necropolis)
    );
}
