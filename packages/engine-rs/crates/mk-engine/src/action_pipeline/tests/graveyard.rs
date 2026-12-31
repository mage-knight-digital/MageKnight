use super::*;
use mk_data::cards::{CARD_ENDLESS_GEM_POUCH, CARD_FIREBALL, CARD_MARCH};
use mk_data::skills::{SKILL_ARYTHEA_DARK_PATHS, SKILL_ARYTHEA_POLARIZATION, SKILL_KRANG_REGENERATE};
use mk_data::tactics::TACTIC_EARLY_BIRD;
use mk_types::hex::HexCoord;
use mk_types::ids::SourceDieId;
use mk_types::modifier::{ActiveModifier, ModifierDuration, ModifierEffect, ModifierScope, ModifierSource, RuleOverride};
use mk_types::pending::{CardManaPayment, RegenerateManaSource};

const DIE_GOLD: &str = "die_gold";
const DIE_BLACK: &str = "die_black";
const MOD_TEST_OVERRIDE: &str = "test_override";

fn place_graveyard(state: &mut GameState, coord: HexCoord, terrain: Terrain) {
    let hex = state.map.hexes.get_mut(&coord.key()).expect("hex exists");
    hex.terrain = terrain;
    hex.site = None;
    hex.enemies.clear();
    hex.rampaging_enemies.clear();
    hex.ruins_token = None;
    crate::movement::place_overlay_tile(state, OverlayTileType::Graveyard, coord)
        .expect("place Graveyard overlay");
}

fn find_adjacent_hex(state: &GameState, origin: HexCoord) -> HexCoord {
    origin
        .neighbors()
        .into_iter()
        .find(|c| state.map.hexes.contains_key(&c.key()))
        .expect("adjacent revealed hex")
}

fn push_rule_override(state: &mut GameState, player_idx: usize, rule: RuleOverride) {
    let player_id = state.players[player_idx].id.clone();
    state.active_modifiers.push(ActiveModifier {
        id: mk_types::ids::ModifierId::from(MOD_TEST_OVERRIDE),
        source: ModifierSource::Card {
            card_id: CardId::from(CARD_MARCH),
            player_id: player_id.clone(),
        },
        duration: ModifierDuration::Turn,
        scope: ModifierScope::SelfScope,
        effect: ModifierEffect::RuleOverride { rule },
        created_at_round: state.round,
        created_by_player_id: player_id,
    });
}

fn graveyard_state_on_day(terrain: Terrain) -> (GameState, UndoStack, HexCoord, HexCoord) {
    let mut state = create_solo_game(42, Hero::Arythea);
    state.round_phase = RoundPhase::PlayerTurns;
    state.phase = GamePhase::Round;
    state.time_of_day = TimeOfDay::Day;

    let origin = state.players[0].position.expect("player position");
    let graveyard_coord = find_adjacent_hex(&state, origin);
    place_graveyard(&mut state, graveyard_coord, terrain);
    // Keep origin clean Plains for moving back off the Graveyard.
    if let Some(h) = state.map.hexes.get_mut(&origin.key()) {
        h.terrain = Terrain::Plains;
        h.site = None;
    }
    (state, UndoStack::new(), origin, graveyard_coord)
}

#[test]
fn graveyard_day_forest_cost_and_night_mana_rules_move_undo() {
    let (mut state, mut undo, origin, graveyard_coord) = graveyard_state_on_day(Terrain::Forest);

    // Underlying terrain cost must ignore Graveyard night rules during Day:
    // Forest=3 (not 5), Desert=5 (not 3), Swamp=5 (not 3).
    assert_eq!(
        crate::movement::get_effective_hex_move_cost(&state, 0, graveyard_coord),
        Some(3)
    );
    let desert_cost = {
        let hex = state.map.hexes.get_mut(&graveyard_coord.key()).unwrap();
        hex.terrain = Terrain::Desert;
        crate::movement::get_effective_hex_move_cost(&state, 0, graveyard_coord)
    };
    assert_eq!(desert_cost, Some(5));
    let swamp_cost = {
        let hex = state.map.hexes.get_mut(&graveyard_coord.key()).unwrap();
        hex.terrain = Terrain::Swamp;
        crate::movement::get_effective_hex_move_cost(&state, 0, graveyard_coord)
    };
    assert_eq!(swamp_cost, Some(5));
    state.map.hexes.get_mut(&graveyard_coord.key()).unwrap().terrain = Terrain::Forest;

    // Move onto Forest+Graveyard during Day -> spends 3 Move points (not 5).
    state.players[0].move_points = 6;
    state.players[0].hand = vec![CardId::from(CARD_FIREBALL), CardId::from(CARD_MARCH)];
    state.players[0].crystals.red = 1;
    state.players[0].pure_mana = vec![ManaToken {
        color: ManaColor::Gold,
        source: ManaTokenSource::Effect,
        cannot_power_spells: false,
    }];
    state.source.dice = vec![
        SourceDie {
            id: SourceDieId::from(DIE_GOLD),
            color: ManaColor::Gold,
            is_depleted: false,
            taken_by_player_id: None,
        },
        SourceDie {
            id: SourceDieId::from(DIE_BLACK),
            color: ManaColor::Black,
            is_depleted: true,
            taken_by_player_id: None,
        },
    ];

    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::Move {
            target: graveyard_coord,
            cost: 3,
        },
        epoch,
    )
    .unwrap();
    assert_eq!(state.players[0].position, Some(graveyard_coord));
    assert_eq!(state.players[0].move_points, 3);
    assert_eq!(state.time_of_day, TimeOfDay::Day);

    // Night rules are active while occupying the Graveyard during Day.
    assert!(crate::mana::is_night_mana_rules(&state, 0));
    assert!(!crate::mana::is_gold_mana_allowed(&state, 0));
    assert!(crate::mana::is_black_mana_allowed(&state, 0));

    // Usable source dice: Day-depleted Black IS usable; non-depleted Gold is NOT.
    let usable_ids: Vec<&str> = crate::mana::usable_source_dice(&state, 0)
        .map(|d| d.id.as_str())
        .collect();
    assert_eq!(usable_ids, vec![DIE_BLACK]);

    // Regenerate must NOT offer Gold token or Gold Source die under Graveyard night rules.
    state.players[0].skills.push(SkillId::from(SKILL_KRANG_REGENERATE));
    let regen_sources = crate::skills::skills_complex::regenerate_sources(&state, 0);
    assert!(
        !regen_sources.contains(&RegenerateManaSource::Token(ManaColor::Gold))
            && !regen_sources.contains(&RegenerateManaSource::SourceDie(ManaColor::Gold)),
        "Regenerate must reject Gold mana on Graveyard during Day: {regen_sources:?}"
    );
    assert!(
        regen_sources.contains(&RegenerateManaSource::SourceDie(ManaColor::Black)),
        "Regenerate should see Black Source die on Graveyard during Day: {regen_sources:?}"
    );

    // Strong Spell (Fireball) CAN be powered with Red crystal + Day-depleted Black die.
    let fireball = mk_data::cards::get_card(CARD_FIREBALL).unwrap();
    assert!(crate::card_payment::can_pay(
        &state,
        0,
        &fireball,
        EffectMode::Powered,
        None,
    ));
    let payments: Vec<CardManaPayment> = crate::card_payment::payments_for_card(
        &state,
        0,
        &fireball,
        EffectMode::Powered,
        crate::card_payment::cost(&fireball, EffectMode::Powered, None).unwrap(),
    )
    .collect();
    assert!(
        payments.iter().any(|p| matches!(
            p,
            CardManaPayment::WithBlack {
                black: mk_types::pending::CardManaSource::Spend(info),
                ..
            } if info.die_id.as_deref() == Some(DIE_BLACK)
        )),
        "expected powered Spell payment using Day-depleted Black die"
    );

    // Powered March (basic green action) CANNOT be paid with Gold token/die without override.
    let march = mk_data::cards::get_card(CARD_MARCH).unwrap();
    assert!(!crate::card_payment::can_pay(
        &state,
        0,
        &march,
        EffectMode::Powered,
        Some(BasicManaColor::Green),
    ));

    // AllowGoldAtNight re-enables Gold payment even while standing in the Graveyard.
    let mut override_state = state.clone();
    push_rule_override(&mut override_state, 0, RuleOverride::AllowGoldAtNight);
    assert!(crate::mana::is_gold_mana_allowed(&override_state, 0));
    assert!(crate::card_payment::can_pay(
        &override_state,
        0,
        &march,
        EffectMode::Powered,
        Some(BasicManaColor::Green),
    ));
    let override_regen = crate::skills::skills_complex::regenerate_sources(&override_state, 0);
    assert!(override_regen.contains(&RegenerateManaSource::SourceDie(ManaColor::Gold)));

    // Moving off Graveyard onto adjacent Plains during the same Day turn immediately restores Day rules.
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::Move {
            target: origin,
            cost: 2,
        },
        epoch,
    )
    .unwrap();
    assert!(!crate::mana::is_night_mana_rules(&state, 0));
    assert!(crate::mana::is_gold_mana_allowed(&state, 0));
    assert!(!crate::mana::is_black_mana_allowed(&state, 0));
    let off_usable_ids: Vec<&str> = crate::mana::usable_source_dice(&state, 0)
        .map(|d| d.id.as_str())
        .collect();
    assert_eq!(off_usable_ids, vec![DIE_GOLD]);

    // Undoing the move back onto the Graveyard immediately restores Graveyard night rules.
    assert!(undo.restore_preserving_epoch(&mut state));
    assert_eq!(state.players[0].position, Some(graveyard_coord));
    assert!(crate::mana::is_night_mana_rules(&state, 0));
    assert!(!crate::mana::is_gold_mana_allowed(&state, 0));
    assert!(crate::mana::is_black_mana_allowed(&state, 0));
}

#[test]
fn graveyard_day_polarization_and_night_conditions() {
    let (mut state, mut undo, _origin, graveyard_coord) = graveyard_state_on_day(Terrain::Plains);
    state.players[0].position = Some(graveyard_coord);
    state.players[0].skills = vec![
        SkillId::from(SKILL_ARYTHEA_POLARIZATION),
        SkillId::from(SKILL_ARYTHEA_DARK_PATHS),
    ];
    state.players[0].hand = vec![CardId::from(CARD_ENDLESS_GEM_POUCH)];

    // Endless Gem Pouch powered grants Black mana (NOT Gold) via IsNightOrUnderground.
    apply_enumerated(&mut state, &mut undo, |action| {
        matches!(
            action,
            LegalAction::PlayCardPowered { card_id, .. }
                if card_id.as_str() == CARD_ENDLESS_GEM_POUCH
        )
    });
    assert!(
        state
            .players[0]
            .pure_mana
            .iter()
            .any(|t| t.color == ManaColor::Black),
        "Endless Gem Pouch powered on Graveyard during Day must grant Black mana"
    );
    assert!(
        !state
            .players[0]
            .pure_mana
            .iter()
            .any(|t| t.color == ManaColor::Gold),
        "Endless Gem Pouch powered on Graveyard during Day must NOT grant Gold mana"
    );
    state.players[0].pure_mana.clear();

    // Dark Paths grants Move 2 (Night/Underground branch) instead of Move 1.
    let before_move = state.players[0].move_points;
    activate_skill(&mut state, &mut undo, SKILL_ARYTHEA_DARK_PATHS);
    assert_eq!(state.players[0].move_points, before_move + 2);

    // Polarization on Graveyard during Day converts depleted Gold -> Black, ignores depleted Black.
    state.source.dice = vec![
        SourceDie {
            id: SourceDieId::from(DIE_GOLD),
            color: ManaColor::Gold,
            is_depleted: true,
            taken_by_player_id: None,
        },
        SourceDie {
            id: SourceDieId::from(DIE_BLACK),
            color: ManaColor::Black,
            is_depleted: true,
            taken_by_player_id: None,
        },
    ];
    assert!(crate::skills::skills_complex::has_polarization_options(
        &state, 0
    ));
    activate_skill(&mut state, &mut undo, SKILL_ARYTHEA_POLARIZATION);
    assert!(
        state.players[0].pending.active.is_none(),
        "only Gold->Black should be offered on Graveyard during Day"
    );
    assert_eq!(state.players[0].pure_mana.len(), 1);
    assert_eq!(state.players[0].pure_mana[0].color, ManaColor::Black);
    assert_eq!(
        state.source.dice[0].taken_by_player_id.as_ref(),
        Some(&state.players[0].id)
    );
    assert!(state.source.dice[1].taken_by_player_id.is_none());
}

#[test]
fn graveyard_multiplayer_hex_isolation() {
    let (mut state, _undo) = setup_two_player_with_skill(Hero::Arythea, SKILL_ARYTHEA_DARK_PATHS);
    state.time_of_day = TimeOfDay::Day;

    let origin = state.players[0].position.expect("p0 pos");
    let graveyard_coord = find_adjacent_hex(&state, origin);
    place_graveyard(&mut state, graveyard_coord, Terrain::Plains);
    if let Some(h) = state.map.hexes.get_mut(&origin.key()) {
        h.terrain = Terrain::Plains;
        h.site = None;
    }

    state.players[0].position = Some(graveyard_coord);
    state.players[1].position = Some(origin);
    state.source.dice = vec![
        SourceDie {
            id: SourceDieId::from(DIE_GOLD),
            color: ManaColor::Gold,
            is_depleted: false,
            taken_by_player_id: None,
        },
        SourceDie {
            id: SourceDieId::from(DIE_BLACK),
            color: ManaColor::Black,
            is_depleted: true,
            taken_by_player_id: None,
        },
    ];

    assert!(crate::mana::is_night_mana_rules(&state, 0));
    assert!(!crate::mana::is_gold_mana_allowed(&state, 0));
    assert!(crate::mana::is_black_mana_allowed(&state, 0));
    assert_eq!(
        crate::mana::usable_source_dice(&state, 0)
            .map(|d| d.id.as_str())
            .collect::<Vec<_>>(),
        vec![DIE_BLACK]
    );

    assert!(!crate::mana::is_night_mana_rules(&state, 1));
    assert!(crate::mana::is_gold_mana_allowed(&state, 1));
    assert!(!crate::mana::is_black_mana_allowed(&state, 1));
    assert_eq!(
        crate::mana::usable_source_dice(&state, 1)
            .map(|d| d.id.as_str())
            .collect::<Vec<_>>(),
        vec![DIE_GOLD]
    );
}

#[test]
fn graveyard_turn_start_mana_night_day_and_skipped_turn() {
    let (mut state, _undo, _origin, graveyard_coord) = graveyard_state_on_day(Terrain::Plains);
    state.players[0].position = Some(graveyard_coord);
    state.players[0].pure_mana.clear();

    // Day start on Graveyard grants NO mana token.
    state.time_of_day = TimeOfDay::Day;
    crate::end_turn::apply_turn_start_site_mana(&mut state, 0);
    assert!(state.players[0].pure_mana.is_empty());

    // Night start on Graveyard grants 1 unrestricted Black mana token.
    state.time_of_day = TimeOfDay::Night;
    crate::end_turn::apply_turn_start_site_mana(&mut state, 0);
    assert_eq!(state.players[0].pure_mana.len(), 1);
    let token = &state.players[0].pure_mana[0];
    assert_eq!(token.color, ManaColor::Black);
    assert_eq!(token.source, ManaTokenSource::Effect);
    assert!(!token.cannot_power_spells);

    // That token can power a strong Spell (with a Red crystal).
    state.players[0].crystals.red = 1;
    let fireball = mk_data::cards::get_card(CARD_FIREBALL).unwrap();
    assert!(crate::card_payment::can_pay(
        &state,
        0,
        &fireball,
        EffectMode::Powered,
        None,
    ));

    // Skipped turn (ROUND_ORDER_TOKEN_FLIPPED) in multiplayer must NOT grant turn-start Black mana.
    let (mut mp, _mp_undo) = setup_two_player_with_skill(Hero::Arythea, SKILL_ARYTHEA_DARK_PATHS);
    mp.time_of_day = TimeOfDay::Night;
    let mp_origin = mp.players[0].position.expect("p0 pos");
    let mp_graveyard = find_adjacent_hex(&mp, mp_origin);
    place_graveyard(&mut mp, mp_graveyard, Terrain::Plains);
    mp.players[0].position = Some(mp_graveyard);
    mp.players[1].position = Some(mp_origin);
    mp.players[0].pure_mana.clear();
    mp.players[1].pure_mana.clear();
    mp.current_player_index = 1; // Player 1 finishes turn; next in order is Player 0.
    mp.players[0].flags.insert(PlayerFlags::ROUND_ORDER_TOKEN_FLIPPED);
    mp.players[1].hand = vec![CardId::from(CARD_MARCH)];
    mp.players[1].flags.insert(PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN);
    let mp_result = crate::end_turn::end_turn(&mut mp, 1).expect("p1 end_turn");
    assert!(matches!(
        mp_result,
        crate::end_turn::EndTurnResult::NextPlayer { next_player_idx: 1 }
    ));
    assert!(
        mp.players[0].pure_mana.is_empty(),
        "skipped player on Graveyard at Night must NOT receive turn-start Black mana"
    );
    assert_eq!(mp.current_player_index, 1);
}

#[test]
fn graveyard_round_transition_tactics_selection_and_extra_turns() {
    // Round 1 (Day) -> Round 2 (Night) via TacticsSelection grants Black token on Turn 1 of Round 2.
    let (mut state, mut undo, _origin, graveyard_coord) = graveyard_state_on_day(Terrain::Plains);
    state.players[0].position = Some(graveyard_coord);
    state.players[0].pure_mana.clear();
    state.players[0].hand.clear();
    state.players[0].deck.clear();
    state.players[0].discard = vec![CardId::from(CARD_MARCH)];
    state.players[0].flags.insert(PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN);
    state.time_of_day = TimeOfDay::Day;

    let result = crate::end_turn::end_turn(&mut state, 0).expect("r1 end_turn");
    assert!(matches!(result, crate::end_turn::EndTurnResult::NextPlayer { next_player_idx: 0 }));
    let result = crate::end_turn::forfeit_turn(&mut state, 0).expect("r1 forfeit_turn announces EoR");
    assert!(matches!(result, crate::end_turn::EndTurnResult::RoundEnded { .. }));
    assert_eq!(state.time_of_day, TimeOfDay::Night);
    assert_eq!(state.round_phase, RoundPhase::TacticsSelection);
    assert!(
        state.players[0].pure_mana.is_empty(),
        "no token granted before TacticsSelection finishes"
    );

    let tactic = state
        .available_tactics
        .iter()
        .find(|t| t.as_str() == TACTIC_EARLY_BIRD)
        .cloned()
        .unwrap_or_else(|| state.available_tactics[0].clone());
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::SelectTactic { tactic_id: tactic },
        epoch,
    )
    .unwrap();
    assert_eq!(state.round_phase, RoundPhase::PlayerTurns);
    assert_eq!(state.players[0].pure_mana.len(), 1);
    assert_eq!(state.players[0].pure_mana[0].color, ManaColor::Black);
    assert!(!state.players[0].pure_mana[0].cannot_power_spells);

    // The Right Moment extra turn on Graveyard during Day grants NO mana token.
    state.time_of_day = TimeOfDay::Day;
    state.players[0].pure_mana.clear();
    state.players[0].hand = vec![CardId::from(CARD_MARCH)];
    state.players[0].deck = vec![CardId::from(CARD_MARCH)];
    state.players[0].flags.insert(PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN);
    state.players[0].tactic_state.extra_turn_pending = true;
    let day_trm_res = crate::end_turn::end_turn(&mut state, 0).expect("day right moment end_turn");
    assert!(matches!(
        day_trm_res,
        crate::end_turn::EndTurnResult::NextPlayer { next_player_idx: 0 }
    ));
    assert!(state.players[0].pure_mana.is_empty());

    // The Right Moment extra turn on Graveyard at Night grants Black token.
    state.time_of_day = TimeOfDay::Night;
    state.players[0].pure_mana.clear();
    state.players[0].hand = vec![CardId::from(CARD_MARCH)];
    state.players[0].deck = vec![CardId::from(CARD_MARCH)];
    state.players[0].flags.insert(PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN);
    state.players[0].tactic_state.extra_turn_pending = true;
    let trm_res = crate::end_turn::end_turn(&mut state, 0).expect("right moment end_turn");
    assert!(matches!(
        trm_res,
        crate::end_turn::EndTurnResult::NextPlayer { next_player_idx: 0 }
    ));
    assert_eq!(state.players[0].pure_mana.len(), 1);
    assert_eq!(state.players[0].pure_mana[0].color, ManaColor::Black);

    // Time Bending extra turn on Graveyard at Night grants Black token.
    state.players[0].pure_mana.clear();
    state.players[0].hand = vec![CardId::from(CARD_MARCH)];
    state.players[0].deck = vec![CardId::from(CARD_MARCH)];
    state.players[0].flags.insert(PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN);
    push_rule_override(&mut state, 0, RuleOverride::TimeBendingActive);
    let tb_res = crate::end_turn::end_turn(&mut state, 0).expect("time bending end_turn");
    assert!(matches!(
        tb_res,
        crate::end_turn::EndTurnResult::NextPlayer { next_player_idx: 0 }
    ));
    assert_eq!(state.players[0].pure_mana.len(), 1);
    assert_eq!(state.players[0].pure_mana[0].color, ManaColor::Black);
}
