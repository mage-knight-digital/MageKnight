//! Golden observation tests pinning the 34-slot action scalar layout and
//! verifying exhaustive choice enrichment against `mk-engine` legal actions.

use mk_engine::action_pipeline::apply_legal_action;
use mk_engine::legal_actions::enumerate_legal_actions_with_undo;
use mk_engine::setup::{create_solo_game, create_two_player_game, place_initial_tiles};
use mk_engine::undo::UndoStack;
use mk_features::action_encoder::{
    encode_actions, SLOT_AMOUNT, SLOT_ATTACK_VALUE, SLOT_CHOICE_INDEX, SLOT_COMBAT_TYPE_MELEE,
    SLOT_COMBAT_TYPE_RANGED, SLOT_COMBAT_TYPE_SIEGE, SLOT_COST, SLOT_ELEMENT_COLD_FIRE,
    SLOT_ELEMENT_FIRE, SLOT_ELEMENT_ICE, SLOT_ELEMENT_PHYSICAL, SLOT_ENEMY_ARMOR,
    SLOT_ENEMY_ATTACK, SLOT_ENEMY_BRUTAL, SLOT_ENEMY_SWIFT, SLOT_HAS_CARD,
    SLOT_HAS_ENEMY_TARGET, SLOT_HAS_UNIT, SLOT_IS_BASIC, SLOT_IS_END, SLOT_IS_POWERED,
    SLOT_IS_SIDEWAYS, SLOT_MANA_COLOR_BLACK, SLOT_MANA_COLOR_BLUE, SLOT_MANA_COLOR_GOLD,
    SLOT_MANA_COLOR_GREEN, SLOT_MANA_COLOR_RED, SLOT_MANA_COLOR_WHITE, SLOT_MOVE_HAS_ENEMIES,
    SLOT_MOVE_HAS_SITE, SLOT_MOVE_PROVOKES_RAMPAGING, SLOT_MOVE_TERRAIN_DIFFICULTY,
    SLOT_MOVE_VALUE, SLOT_NUM_MANA, SLOT_REQUIRED_BLOCK, SLOT_TARGET_DQ, SLOT_TARGET_DR,
};
use mk_features::types::{scale, terrain_difficulty, ACTION_SCALAR_DIM};
use mk_features::{
    ACTION_TYPE_VOCAB, CARD_VOCAB, ENEMY_VOCAB, SOURCE_VOCAB, UNIT_VOCAB,
};
use mk_types::effect::CardEffect;
use mk_types::enums::{
    AttackElement, BasicManaColor, CombatPhase, CombatType, Element, EnemyAbilityType, EnemyColor,
    Hero, ManaColor, ManaSourceType, RampagingEnemyType, ResistanceElement, RoundPhase, SidewaysAs,
    SiteType, Terrain, UnitState,
};
use mk_types::hex::HexCoord;
use mk_types::ids::{
    CardId, CombatInstanceId, EnemyId, EnemyTokenId, SkillId, SourceDieId, UnitId, UnitInstanceId,
};
use mk_types::legal_action::{LegalAction, ManaSourceInfo};
use mk_types::pending::{
    ActivePending, AltemMagesManaScaling, CardManaPayment, CardManaSource, ChoiceResolution,
    InvocationOption, KnowYourPreyApplyOption, PeacefulMomentOption, PendingChoice,
    PolarizationOption, PolarizationSourceType, RegenerateManaSource, SelectEnemyTemplate,
    ShapeshiftCardOption, UnitAbilityChoiceOption,
};
use mk_types::state::{
    CombatEnemy, CombatState, GameState, HexEnemy, KeptEnemyToken, PlayerUnit, Site, SourceDie,
};
use mk_data::cards::{
    CARD_BLOOD_RAGE, CARD_FIREBALL, CARD_ICE_BOLT, CARD_INTIMIDATE, CARD_MARCH,
    CARD_MYSTERIOUS_BOX, CARD_RAGE, CARD_RUBY_RING, CARD_SWIFTNESS, CARD_WOUND,
};
use mk_data::enemies::{
    ENEMY_ELEMENTAL_PRIESTS, ENEMY_FREEZERS, ENEMY_HYDRA, ENEMY_MINOTAUR, ENEMY_PROWLERS,
};
use mk_data::enemy_piles::format_enemy_token_id;
use mk_data::skills::SKILL_GOLDYX_SOURCE_OPENING;
use mk_data::units::{UNIT_FIRE_MAGES, UNIT_FORESTERS, UNIT_PEASANTS};

// Named ID constants (No Magic Strings policy)

const UNIT_INST_0: &str = "unit_0";
const UNIT_INST_1: &str = "unit_1";

const ENEMY_INST_0: &str = "enemy_0";
const ENEMY_INST_1: &str = "enemy_1";
const ENEMY_INST_2: &str = "enemy_2";

const DIE_0: &str = "die_0";
const DIE_1: &str = "die_1";

const ACTION_TYPE_MOVE: &str = "MOVE";
const ACTION_TYPE_PLAY_CARD: &str = "PLAY_CARD";
const ACTION_TYPE_DECLARE_BLOCK: &str = "DECLARE_BLOCK";
const ACTION_TYPE_RESOLVE_ATTACK: &str = "RESOLVE_ATTACK";
const ACTION_TYPE_RESOLVE_CHOICE: &str = "RESOLVE_CHOICE";

const SOURCE_NORMAL_MOVE: &str = "normal.move";
const SOURCE_NORMAL_PLAY_POWERED: &str = "normal.play_card.powered";

fn make_unit(instance_id: &str, unit_id: &str, level: u8, state: UnitState, wounded: bool) -> PlayerUnit {
    PlayerUnit {
        instance_id: UnitInstanceId::from(instance_id),
        unit_id: UnitId::from(unit_id),
        level,
        state,
        wounded,
        poisoned: false,
        used_resistance_this_combat: false,
        used_ability_indices: Vec::new(),
        mana_token: None,
    }
}

fn make_combat_enemy(
    instance_id: &str,
    enemy_id: &str,
    is_summoner_hidden: bool,
) -> CombatEnemy {
    CombatEnemy {
        instance_id: CombatInstanceId::from(instance_id),
        enemy_id: EnemyId::from(enemy_id),
        is_blocked: false,
        is_defeated: false,
        damage_assigned: false,
        is_required_for_conquest: true,
        summoned_by_instance_id: None,
        is_summoner_hidden,
        attacks_blocked: vec![false],
        attacks_damage_assigned: vec![false],
        attacks_cancelled: vec![false],
        origin: Default::default(),
    }
}

fn make_choice(options: Vec<CardEffect>, resolution: ChoiceResolution) -> ActivePending {
    ActivePending::Choice(PendingChoice {
        card_id: None,
        skill_id: None,
        unit_instance_id: None,
        options,
        continuation: Vec::new(),
        movement_bonus_applied: false,
        resolution,
    })
}

fn known_vocab_id(vocab: &mk_features::vocab::Vocabulary, name: &str) -> u16 {
    let id = vocab.encode(name);
    assert!(id > 0, "expected known vocab entry for {name:?}, got <UNK> (0)");
    id
}

fn known_action_type(name: &str) -> u16 {
    known_vocab_id(&ACTION_TYPE_VOCAB, name)
}

fn known_source(name: &str) -> u16 {
    known_vocab_id(&SOURCE_VOCAB, name)
}

fn known_card(name: &str) -> u16 {
    known_vocab_id(&CARD_VOCAB, name)
}

fn known_unit(name: &str) -> u16 {
    known_vocab_id(&UNIT_VOCAB, name)
}

fn known_enemy(name: &str) -> u16 {
    known_vocab_id(&ENEMY_VOCAB, name)
}

fn golden_scalars(entries: &[(usize, f32)]) -> Vec<f32> {
    let mut expected = vec![0.0f32; ACTION_SCALAR_DIM];
    for &(slot, val) in entries {
        expected[slot] = val;
    }
    expected
}

fn setup_base_state() -> GameState {
    let mut state = create_solo_game(42, Hero::Arythea);
    place_initial_tiles(&mut state);
    state.round_phase = RoundPhase::PlayerTurns;
    state
}

#[test]
fn volkare_attack_encodes_defender_and_distinguishes_responses() {
    use mk_engine::legal_actions::enumerate_legal_actions;
    use mk_engine::volkare::{initiate_volkare_attack, spawn_volkare, VolkareAttackOptions};
    use mk_engine::volkare_army::create_volkare_army;
    use mk_features::{encode_step, MODE_VOCAB};
    use mk_types::legal_action::VolkareAttackDecision;
    use mk_types::state::{VolkareFleeConsequence, VolkareMovementMode};

    const MODE: &str = "pending_volkare_attack";
    const ACTION: &str = "RESOLVE_VOLKARE_ATTACK";
    const FLEE: &str = "volkare_attack.flee";
    const FULL: &str = "volkare_attack.full_turn";
    const LIMITED: &str = "volkare_attack.limited";
    const IS_CURRENT: usize = 8;

    let mut state = create_two_player_game(42, Hero::Goldyx, Hero::Tovak);
    place_initial_tiles(&mut state);
    state.round_phase = RoundPhase::PlayerTurns;
    spawn_volkare(
        &mut state,
        Some(HexCoord::new(0, 0)),
        VolkareMovementMode::Moving,
    );
    state.current_player_index = (state.turn_order.len() - 1) as u32;
    state.volkare.as_mut().unwrap().army = Some(create_volkare_army(
        4,
        false,
        &mut state.enemy_tokens,
        &mut state.rng,
    ));
    let options = VolkareAttackOptions::standard(&state, 1, VolkareFleeConsequence::None).unwrap();
    initiate_volkare_attack(&mut state, options).unwrap();

    let legal = enumerate_legal_actions(&state, 1);
    let step = encode_step(&state, 1, &legal);
    assert_eq!(step.state.scalars[IS_CURRENT], 1.0);
    let other = mk_features::state_encoder::encode_state(&state, 0);
    assert_eq!(other.scalars[IS_CURRENT], 0.0);
    assert_eq!(step.state.mode_id, known_vocab_id(&MODE_VOCAB, MODE));
    assert_eq!(step.actions.len(), 3);
    for (decision, source) in [
        (VolkareAttackDecision::Flee, FLEE),
        (VolkareAttackDecision::FaceVolkareFullTurn, FULL),
        (VolkareAttackDecision::FaceVolkareLimited, LIMITED),
    ] {
        let choice = LegalAction::ResolveVolkareAttack { decision };
        let idx = legal.actions.iter().position(|a| *a == choice).unwrap();
        assert_eq!(step.actions[idx].action_type_id, known_action_type(ACTION));
        assert_eq!(step.actions[idx].source_id, known_source(source));
    }
}

// =============================================================================
// Golden observation tests: numeric v2 slot layout, movement, cards, combat
// =============================================================================

#[test]
fn golden_v2_slot_indices_are_pinned_independently_of_encoder() {
    assert_eq!(mk_features::FEATURE_ENCODING_VERSION, 6);
    assert_eq!(ACTION_SCALAR_DIM, 34);

    // Pin every scalar slot index to its exact v2 wire position so swapping any
    // two `SLOT_*` constants breaks this test instead of silently shifting model inputs.
    assert_eq!(SLOT_AMOUNT, 0);
    assert_eq!(SLOT_IS_POWERED, 1);
    assert_eq!(SLOT_IS_BASIC, 2);
    assert_eq!(SLOT_IS_SIDEWAYS, 3);
    assert_eq!(SLOT_TARGET_DQ, 4);
    assert_eq!(SLOT_TARGET_DR, 5);
    assert_eq!(SLOT_NUM_MANA, 6);
    assert_eq!(SLOT_HAS_ENEMY_TARGET, 7);
    assert_eq!(SLOT_HAS_CARD, 8);
    assert_eq!(SLOT_HAS_UNIT, 9);
    assert_eq!(SLOT_COST, 10);
    assert_eq!(SLOT_IS_END, 11);
    assert_eq!(SLOT_MANA_COLOR_RED, 12);
    assert_eq!(SLOT_MANA_COLOR_BLUE, 13);
    assert_eq!(SLOT_MANA_COLOR_GREEN, 14);
    assert_eq!(SLOT_MANA_COLOR_WHITE, 15);
    assert_eq!(SLOT_MANA_COLOR_GOLD, 16);
    assert_eq!(SLOT_MANA_COLOR_BLACK, 17);
    assert_eq!(SLOT_MOVE_VALUE, 18);
    assert_eq!(SLOT_CHOICE_INDEX, 19);
    assert_eq!(SLOT_COMBAT_TYPE_MELEE, 20);
    assert_eq!(SLOT_COMBAT_TYPE_RANGED, 21);
    assert_eq!(SLOT_COMBAT_TYPE_SIEGE, 22);
    assert_eq!(SLOT_ELEMENT_PHYSICAL, 23);
    assert_eq!(SLOT_ELEMENT_FIRE, 24);
    assert_eq!(SLOT_ELEMENT_ICE, 25);
    assert_eq!(SLOT_ELEMENT_COLD_FIRE, 26);
    // Disjoint Move hex-context slots share 24..=26 with Fire/Ice/ColdFire.
    assert_eq!(SLOT_MOVE_TERRAIN_DIFFICULTY, 24);
    assert_eq!(SLOT_MOVE_HAS_SITE, 25);
    assert_eq!(SLOT_MOVE_HAS_ENEMIES, 26);
    assert_eq!(SLOT_MOVE_PROVOKES_RAMPAGING, 27);
    assert_eq!(SLOT_ATTACK_VALUE, 28);
    assert_eq!(SLOT_REQUIRED_BLOCK, 29);
    assert_eq!(SLOT_ENEMY_ATTACK, 30);
    assert_eq!(SLOT_ENEMY_SWIFT, 31);
    assert_eq!(SLOT_ENEMY_BRUTAL, 32);
    assert_eq!(SLOT_ENEMY_ARMOR, 33);

    // Also pin a representative powered card play directly against a literal 34-element wire vector.
    let state = setup_base_state();
    let encoded = &encode_actions(
        &state,
        0,
        &[LegalAction::PlayCardPowered {
            hand_index: 0,
            card_id: CardId::from(CARD_SWIFTNESS),
            mana_color: Some(BasicManaColor::White),
        }],
    )[0];
    let expected_wire: [f32; 34] = [
        0.3, // 0: amount (3/10)
        1.0, // 1: is_powered
        0.0, // 2: is_basic
        0.0, // 3: is_sideways
        0.0, // 4: dq
        0.0, // 5: dr
        0.2, // 6: num_mana (1/5)
        0.0, // 7: has_enemy_target
        1.0, // 8: has_card
        0.0, // 9: has_unit
        0.0, // 10: cost
        0.0, // 11: is_end
        0.0, // 12: mana red
        0.0, // 13: mana blue
        0.0, // 14: mana green
        1.0, // 15: mana white
        0.0, // 16: mana gold
        0.0, // 17: mana black
        0.0, // 18: move_value
        0.0, // 19: choice_index
        0.0, // 20: melee
        1.0, // 21: ranged
        0.0, // 22: siege
        1.0, // 23: physical
        0.0, // 24: fire / move_terrain_difficulty
        0.0, // 25: ice / move_has_site
        0.0, // 26: coldfire / move_has_enemies
        0.0, // 27: move_provokes_rampaging
        0.3, // 28: attack_value (3/10)
        0.0, // 29: required_block
        0.0, // 30: enemy_attack
        0.0, // 31: enemy_swift
        0.0, // 32: enemy_brutal
        0.0, // 33: enemy_armor
    ];
    assert_eq!(encoded.scalars.as_slice(), &expected_wire);
}

#[test]
fn golden_move_action_pins_disjoint_hex_context_slots() {
    let mut state = setup_base_state();
    let origin = HexCoord::new(0, 0);
    let target = HexCoord::new(1, 0);
    let rampaging_hex = HexCoord::new(1, -1); // adjacent to both (0,0) and (1,0)
    state.players[0].position = Some(origin);

    // Populate target hex with Forest terrain, a Keep site, and an enemy
    let target_hex = state.map.hexes.get_mut(&target.key()).unwrap();
    target_hex.terrain = Terrain::Forest;
    target_hex.site = Some(Site {
        site_type: SiteType::Keep,
        owner: None,
        is_conquered: false,
        is_burned: false,
        is_secret: false,
        city_color: None,
        mine_color: None,
        deep_mine_colors: None,
    });
    target_hex.enemies.clear();
    target_hex.enemies.push(HexEnemy {
        token_id: EnemyTokenId::from(format_enemy_token_id(ENEMY_PROWLERS, 1)),
        color: EnemyColor::Green,
        is_revealed: true,
    });

    // Place a rampaging enemy adjacent to both origin and target so moving provokes it
    let ramp_hex = state.map.hexes.get_mut(&rampaging_hex.key()).unwrap();
    ramp_hex.rampaging_enemies.clear();
    ramp_hex.rampaging_enemies.push(RampagingEnemyType::OrcMarauder);
    ramp_hex.enemies.clear();
    ramp_hex.enemies.push(HexEnemy {
        token_id: EnemyTokenId::from(format_enemy_token_id(ENEMY_PROWLERS, 1)),
        color: EnemyColor::Green,
        is_revealed: true,
    });

    let action = LegalAction::Move { target, cost: 3 };
    let encoded = &encode_actions(&state, 0, &[action])[0];

    assert_eq!(encoded.action_type_id, known_action_type(ACTION_TYPE_MOVE));
    assert_eq!(encoded.source_id, known_source(SOURCE_NORMAL_MOVE));
    assert_eq!(encoded.card_id, 0);
    assert_eq!(encoded.unit_id, 0);
    assert_eq!(encoded.enemy_id, 0);
    assert_eq!(
        encoded.scalars,
        golden_scalars(&[
            (SLOT_TARGET_DQ, scale(1.0, 10.0)),
            (SLOT_TARGET_DR, 0.0),
            (SLOT_COST, scale(3.0, 10.0)),
            (SLOT_MOVE_TERRAIN_DIFFICULTY, terrain_difficulty(Terrain::Forest)),
            (SLOT_MOVE_HAS_SITE, 1.0),
            (SLOT_MOVE_HAS_ENEMIES, 1.0),
            (SLOT_MOVE_PROVOKES_RAMPAGING, 1.0),
        ])
    );
}

#[test]
fn golden_powered_card_play_pins_all_34_slots() {
    let state = setup_base_state();
    let action = LegalAction::PlayCardPowered {
        hand_index: 0,
        card_id: CardId::from(CARD_SWIFTNESS),
        mana_color: Some(BasicManaColor::White),
    };
    let encoded = &encode_actions(&state, 0, &[action])[0];

    assert_eq!(encoded.action_type_id, known_action_type(ACTION_TYPE_PLAY_CARD));
    assert_eq!(encoded.source_id, known_source(SOURCE_NORMAL_PLAY_POWERED));
    assert_eq!(encoded.card_id, known_card(CARD_SWIFTNESS));
    assert_eq!(
        encoded.scalars,
        golden_scalars(&[
            (SLOT_AMOUNT, scale(3.0, 10.0)),
            (SLOT_IS_POWERED, 1.0),
            (SLOT_NUM_MANA, scale(1.0, 5.0)),
            (SLOT_HAS_CARD, 1.0),
            (SLOT_MANA_COLOR_WHITE, 1.0),
            (SLOT_COMBAT_TYPE_RANGED, 1.0),
            (SLOT_ELEMENT_PHYSICAL, 1.0),
            (SLOT_ATTACK_VALUE, scale(3.0, 10.0)),
        ])
    );
}

#[test]
fn golden_sideways_card_play_pins_all_34_slots() {
    let state = setup_base_state();
    let action = LegalAction::PlayCardSideways {
        hand_index: 0,
        card_id: CardId::from(CARD_MARCH),
        sideways_as: SidewaysAs::Attack,
    };
    let encoded = &encode_actions(&state, 0, &[action])[0];

    assert_eq!(encoded.card_id, known_card(CARD_MARCH));
    assert_eq!(
        encoded.scalars,
        golden_scalars(&[
            (SLOT_AMOUNT, scale(1.0, 10.0)),
            (SLOT_IS_SIDEWAYS, 1.0),
            (SLOT_HAS_CARD, 1.0),
            (SLOT_ATTACK_VALUE, scale(1.0, 10.0)),
        ])
    );
}

#[test]
fn faction_leader_observations_and_legal_blocks_use_the_combat_level() {
    use mk_data::faction_leaders::{ENEMY_DARK_CRUSADER_LEADER, ENEMY_ELEMENTALIST_LEADER};
    use mk_engine::combat::{execute_enter_combat_entries, CombatEnemyEntry, EnterCombatOptions};
    use mk_engine::legal_actions::enumerate_legal_actions;
    use mk_types::enums::Faction;

    let elementalist = known_enemy(ENEMY_ELEMENTALIST_LEADER);
    let crusader = known_enemy(ENEMY_DARK_CRUSADER_LEADER);
    let declare_block = known_action_type(ACTION_TYPE_DECLARE_BLOCK);
    assert_ne!(elementalist, crusader);

    // Each row pins effective armor, primary damage, element one-hot, Swift and number of blocks.
    // Level 9 Elementalist is Elusive (3/6): effective armor in unblocked Block phase is 6.0;
    // Swift doubles required block (4.0 -> 8.0) in both state_encoder and DeclareBlock.
    for (faction, level, id, armor, attack, element, swift, blocks) in [
        (Faction::Elementalist, 9, elementalist, 6.0, 4.0, [0.0, 0.0, 1.0, 0.0], 1.0, 3),
        (Faction::Elementalist, 12, elementalist, 4.0, 8.0, [0.0, 1.0, 0.0, 0.0], 0.0, 2),
        (Faction::DarkCrusaders, 1, crusader, 5.0, 5.0, [1.0, 0.0, 0.0, 0.0], 0.0, 1),
        (Faction::DarkCrusaders, 10, crusader, 4.0, 0.0, [0.0; 4], 0.0, 0),
    ] {
        let mut state = setup_base_state();
        let entry = CombatEnemyEntry::faction_leader(faction, level, None, true);
        execute_enter_combat_entries(
            &mut state, 0, &[entry], false, None, EnterCombatOptions::default(),
        )
        .unwrap();
        state.combat.as_mut().unwrap().phase = CombatPhase::Block;
        state.players[0].combat_accumulator.block_elements.cold_fire = 8;

        let legal = enumerate_legal_actions(&state, 0);
        let step = mk_features::encode_step(&state, 0, &legal);
        assert_eq!(step.state.combat_enemy_ids, [id]);
        let enemy = &step.state.combat_enemy_scalars[0];
        let expected_req = if swift > 0.0 { attack * 2.0 } else { attack };
        assert_eq!(enemy[0], scale(armor, 20.0));
        assert_eq!(enemy[1], scale(attack, 10.0));
        assert_eq!(enemy[2..6], element);
        assert_eq!(enemy[11], swift);
        assert_eq!(enemy[18], scale(expected_req, 20.0));

        let declarations: Vec<_> = step.actions.iter()
            .filter(|action| action.action_type_id == declare_block)
            .collect();
        assert_eq!(declarations.len(), blocks);
        for (atk_idx, action) in declarations.iter().enumerate() {
            assert_eq!(action.enemy_id, id);
            assert_eq!(action.scalars[SLOT_CHOICE_INDEX], scale(atk_idx as f32, 5.0));
            assert_eq!(action.scalars[SLOT_ENEMY_ARMOR], scale(armor, 20.0));
            assert_eq!(action.scalars[SLOT_ENEMY_ATTACK], scale(attack, 10.0));
            assert_eq!(action.scalars[SLOT_REQUIRED_BLOCK], scale(expected_req, 20.0));
            assert_eq!(action.scalars[SLOT_ENEMY_SWIFT], swift);
        }
    }
}

#[test]
fn golden_combat_declare_block_and_resolve_attack_pin_all_34_slots() {
    let mut state = setup_base_state();
    state.combat = Some(Box::new(CombatState {
        phase: CombatPhase::Block,
        enemies: vec![
            make_combat_enemy(ENEMY_INST_0, ENEMY_FREEZERS, false), // attack 3, armor 7, Swift
            make_combat_enemy(ENEMY_INST_1, ENEMY_MINOTAUR, false), // attack 5, armor 5, Brutal
        ],
        declared_attack_type: Some(CombatType::Siege),
        ..CombatState::default()
    }));

    let block_swift = LegalAction::DeclareBlock {
        enemy_instance_id: CombatInstanceId::from(ENEMY_INST_0),
        attack_index: 0,
    };
    let block_brutal = LegalAction::DeclareBlock {
        enemy_instance_id: CombatInstanceId::from(ENEMY_INST_1),
        attack_index: 0,
    };
    let resolve_attack = LegalAction::ResolveAttack;
    let encoded = encode_actions(&state, 0, &[block_swift, block_brutal, resolve_attack]);

    assert_eq!(encoded[0].action_type_id, known_action_type(ACTION_TYPE_DECLARE_BLOCK));
    assert_eq!(encoded[0].enemy_id, known_enemy(ENEMY_FREEZERS));
    assert_eq!(
        encoded[0].scalars,
        golden_scalars(&[
            (SLOT_HAS_ENEMY_TARGET, 1.0),
            (SLOT_ELEMENT_ICE, 1.0),
            (SLOT_REQUIRED_BLOCK, scale(6.0, 20.0)),
            (SLOT_ENEMY_ATTACK, scale(3.0, 10.0)),
            (SLOT_ENEMY_SWIFT, 1.0),
            (SLOT_ENEMY_ARMOR, scale(7.0, 20.0)),
        ])
    );

    assert_eq!(encoded[1].enemy_id, known_enemy(ENEMY_MINOTAUR));
    assert_eq!(
        encoded[1].scalars,
        golden_scalars(&[
            (SLOT_HAS_ENEMY_TARGET, 1.0),
            (SLOT_ELEMENT_PHYSICAL, 1.0),
            (SLOT_REQUIRED_BLOCK, scale(5.0, 20.0)),
            (SLOT_ENEMY_ATTACK, scale(5.0, 10.0)),
            (SLOT_ENEMY_BRUTAL, 1.0),
            (SLOT_ENEMY_ARMOR, scale(5.0, 20.0)),
        ])
    );

    assert_eq!(encoded[2].action_type_id, known_action_type(ACTION_TYPE_RESOLVE_ATTACK));
    assert_eq!(
        encoded[2].scalars,
        golden_scalars(&[(SLOT_COMBAT_TYPE_SIEGE, 1.0)])
    );
}

// =============================================================================
// Choice enrichment: Done/Skip offsets, concrete target IDs, and legal ordering
// =============================================================================

#[test]
fn ready_units_budget_done_offset_and_unit_order_match_legal_actions() {
    let mut state = setup_base_state();
    state.players[0].units.push(make_unit(
        UNIT_INST_0,
        UNIT_PEASANTS,
        1,
        UnitState::Spent,
        false,
    ));
    state.players[0].units.push(make_unit(
        UNIT_INST_1,
        UNIT_FORESTERS,
        1,
        UnitState::Spent,
        false,
    ));
    state.players[0].pending.active = Some(make_choice(
        vec![CardEffect::Noop, CardEffect::Noop, CardEffect::Noop],
        ChoiceResolution::ReadyUnitsBudgetSelect {
            eligible_unit_indices: vec![1, 0], // deliberately reversed order
            remaining_levels: 3,
        },
    ));

    let undo = UndoStack::new();
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert_eq!(
        legal.actions,
        vec![
            LegalAction::ResolveChoice { choice_index: 0 },
            LegalAction::ResolveChoice { choice_index: 1 },
            LegalAction::ResolveChoice { choice_index: 2 },
        ]
    );
    let encoded = encode_actions(&state, 0, &legal.actions);

    // Index 0 = Done: no unit_id, SLOT_IS_END = 1.0, SLOT_HAS_UNIT = 0.0
    assert_eq!(encoded[0].action_type_id, known_action_type(ACTION_TYPE_RESOLVE_CHOICE));
    assert_eq!(encoded[0].unit_id, 0);
    assert_eq!(
        encoded[0].scalars,
        golden_scalars(&[(SLOT_CHOICE_INDEX, 0.0), (SLOT_IS_END, 1.0)])
    );

    // Index 1 = eligible_unit_indices[0] = units[1] = foresters
    assert_eq!(encoded[1].unit_id, known_unit(UNIT_FORESTERS));
    assert_eq!(
        encoded[1].scalars,
        golden_scalars(&[(SLOT_CHOICE_INDEX, scale(1.0, 5.0)), (SLOT_HAS_UNIT, 1.0)])
    );

    // Index 2 = eligible_unit_indices[1] = units[0] = peasants
    assert_eq!(encoded[2].unit_id, known_unit(UNIT_PEASANTS));
    assert_eq!(
        encoded[2].scalars,
        golden_scalars(&[(SLOT_CHOICE_INDEX, scale(2.0, 5.0)), (SLOT_HAS_UNIT, 1.0)])
    );
}

#[test]
fn wings_of_night_handles_zero_and_nonzero_done_offsets() {
    let mut state = setup_base_state();
    state.combat = Some(Box::new(CombatState {
        phase: CombatPhase::RangedSiege,
        enemies: vec![
            make_combat_enemy(ENEMY_INST_0, ENEMY_PROWLERS, false),
            make_combat_enemy(ENEMY_INST_1, ENEMY_MINOTAUR, false),
        ],
        ..CombatState::default()
    }));

    // targets_so_far == 0: no Done option; index 0 is ENEMY_INST_0
    state.players[0].pending.active = Some(make_choice(
        vec![CardEffect::Noop, CardEffect::Noop],
        ChoiceResolution::WingsOfNightTarget {
            eligible_enemy_ids: vec![ENEMY_INST_0.to_string(), ENEMY_INST_1.to_string()],
            targets_so_far: 0,
        },
    ));
    let undo = UndoStack::new();
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let encoded = encode_actions(&state, 0, &legal.actions);
    assert_eq!(encoded.len(), 2);
    assert_eq!(encoded[0].enemy_id, known_enemy(ENEMY_PROWLERS));
    assert_eq!(encoded[0].scalars[SLOT_HAS_ENEMY_TARGET], 1.0);
    assert_eq!(encoded[0].scalars[SLOT_IS_END], 0.0);
    assert_eq!(encoded[1].enemy_id, known_enemy(ENEMY_MINOTAUR));

    // targets_so_far == 1: index 0 is Done; enemies shifted to indices 1..=2
    state.players[0].pending.active = Some(make_choice(
        vec![CardEffect::Noop, CardEffect::Noop, CardEffect::Noop],
        ChoiceResolution::WingsOfNightTarget {
            eligible_enemy_ids: vec![ENEMY_INST_1.to_string(), ENEMY_INST_0.to_string()],
            targets_so_far: 1,
        },
    ));
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let encoded = encode_actions(&state, 0, &legal.actions);
    assert_eq!(encoded.len(), 3);
    assert_eq!(encoded[0].enemy_id, 0);
    assert_eq!(encoded[0].scalars[SLOT_IS_END], 1.0);
    assert_eq!(encoded[0].scalars[SLOT_HAS_ENEMY_TARGET], 0.0);
    assert_eq!(encoded[1].enemy_id, known_enemy(ENEMY_MINOTAUR));
    assert_eq!(encoded[1].scalars[SLOT_HAS_ENEMY_TARGET], 1.0);
    assert_eq!(encoded[2].enemy_id, known_enemy(ENEMY_PROWLERS));
    assert_eq!(encoded[2].scalars[SLOT_HAS_ENEMY_TARGET], 1.0);
}

#[test]
fn forked_lightning_trailing_done_and_hidden_enemy_privacy() {
    let mut state = setup_base_state();
    state.combat = Some(Box::new(CombatState {
        phase: CombatPhase::RangedSiege,
        enemies: vec![
            make_combat_enemy(ENEMY_INST_0, ENEMY_PROWLERS, false), // already targeted
            make_combat_enemy(ENEMY_INST_1, ENEMY_MINOTAUR, false), // eligible[0]
            make_combat_enemy(ENEMY_INST_2, ENEMY_FREEZERS, true),  // eligible[1], hidden summoner
        ],
        ..CombatState::default()
    }));
    state.players[0].pending.active = Some(make_choice(
        vec![CardEffect::Noop, CardEffect::Noop, CardEffect::Noop],
        ChoiceResolution::ForkedLightningTarget {
            remaining: 2,
            already_targeted: vec![ENEMY_INST_0.to_string()],
        },
    ));

    let undo = UndoStack::new();
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let encoded = encode_actions(&state, 0, &legal.actions);
    assert_eq!(encoded.len(), 3);

    // Index 0: visible minotaur
    assert_eq!(encoded[0].enemy_id, known_enemy(ENEMY_MINOTAUR));
    assert_eq!(encoded[0].scalars[SLOT_HAS_ENEMY_TARGET], 1.0);
    assert_eq!(encoded[0].scalars[SLOT_IS_END], 0.0);

    // Index 1: hidden summoner enemy — enemy_id must stay 0 (hidden), still an enemy target
    assert_eq!(encoded[1].enemy_id, 0);
    assert_eq!(encoded[1].scalars[SLOT_HAS_ENEMY_TARGET], 1.0);
    assert_eq!(encoded[1].scalars[SLOT_IS_END], 0.0);

    // Index 2: trailing Done option
    assert_eq!(encoded[2].enemy_id, 0);
    assert_eq!(encoded[2].scalars[SLOT_IS_END], 1.0);
    assert_eq!(encoded[2].scalars[SLOT_HAS_ENEMY_TARGET], 0.0);
}

#[test]
fn discard_for_crystal_optional_skip_offset_and_card_ids() {
    let mut state = setup_base_state();
    state.players[0].pending.active = Some(make_choice(
        vec![CardEffect::Noop, CardEffect::Noop, CardEffect::Noop],
        ChoiceResolution::DiscardForCrystalSelect {
            eligible_card_ids: vec![CardId::from(CARD_RAGE), CardId::from(CARD_MARCH)],
            optional: true,
            consume_savage_harvesting: false,
        },
    ));

    let undo = UndoStack::new();
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let encoded = encode_actions(&state, 0, &legal.actions);
    assert_eq!(encoded.len(), 3);

    // Index 0 = Skip
    assert_eq!(encoded[0].card_id, 0);
    assert_eq!(encoded[0].scalars[SLOT_HAS_CARD], 0.0);
    assert_eq!(encoded[0].scalars[SLOT_IS_END], 0.0);

    // Index 1..=2 = eligible_card_ids[0..=1]
    assert_eq!(encoded[1].card_id, known_card(CARD_RAGE));
    assert_eq!(encoded[1].scalars[SLOT_HAS_CARD], 1.0);
    assert_eq!(encoded[2].card_id, known_card(CARD_MARCH));
    assert_eq!(encoded[2].scalars[SLOT_HAS_CARD], 1.0);
}

#[test]
fn source_opening_skip_and_die_colors_match_live_skill_choice() {
    let mut state = create_two_player_game(42, Hero::Goldyx, Hero::Tovak);
    state.round_phase = RoundPhase::PlayerTurns;
    state.players[0]
        .skills
        .push(SkillId::from(SKILL_GOLDYX_SOURCE_OPENING));
    state.source.dice = vec![
        SourceDie {
            id: SourceDieId::from(DIE_0),
            color: ManaColor::Red,
            is_depleted: false,
            taken_by_player_id: None,
        },
        SourceDie {
            id: SourceDieId::from(DIE_1),
            color: ManaColor::Blue,
            is_depleted: false,
            taken_by_player_id: None,
        },
    ];

    let mut undo = UndoStack::new();
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let use_skill = LegalAction::UseSkill {
        skill_id: SkillId::from(SKILL_GOLDYX_SOURCE_OPENING),
    };
    assert!(legal.actions.contains(&use_skill));
    apply_legal_action(&mut state, &mut undo, 0, &use_skill, legal.epoch).unwrap();

    let choice_legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let resolve_actions: Vec<_> = choice_legal
        .actions
        .iter()
        .filter(|a| matches!(a, LegalAction::ResolveChoice { .. }))
        .cloned()
        .collect();
    assert_eq!(resolve_actions.len(), 3);
    let encoded = encode_actions(&state, 0, &resolve_actions);

    // Index 0 = Skip (no mana color)
    assert_eq!(
        encoded[0].scalars,
        golden_scalars(&[(SLOT_CHOICE_INDEX, 0.0)])
    );
    // Index 1 = DIE_0 (Red)
    assert_eq!(
        encoded[1].scalars,
        golden_scalars(&[
            (SLOT_CHOICE_INDEX, scale(1.0, 5.0)),
            (SLOT_MANA_COLOR_RED, 1.0),
        ])
    );
    // Index 2 = DIE_1 (Blue)
    assert_eq!(
        encoded[2].scalars,
        golden_scalars(&[
            (SLOT_CHOICE_INDEX, scale(2.0, 5.0)),
            (SLOT_MANA_COLOR_BLUE, 1.0),
        ])
    );
}

#[test]
fn mana_color_and_offer_choice_resolutions_encode_colors_cards_and_order() {
    let mut state = setup_base_state();
    state.offers.advanced_actions = vec![
        CardId::from(CARD_ICE_BOLT),   // Blue AA
        CardId::from(CARD_BLOOD_RAGE), // Red AA
        CardId::from(CARD_INTIMIDATE), // Red AA
    ];

    // BloodBasicAaSelect filters AAs by Red color in offer order
    state.players[0].pending.active = Some(make_choice(
        vec![CardEffect::Noop, CardEffect::Noop],
        ChoiceResolution::BloodBasicAaSelect {
            color: BasicManaColor::Red,
        },
    ));
    let undo = UndoStack::new();
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let encoded = encode_actions(&state, 0, &legal.actions);
    assert_eq!(encoded.len(), 2);
    assert_eq!(encoded[0].card_id, known_card(CARD_BLOOD_RAGE));
    assert_eq!(encoded[0].scalars[SLOT_HAS_CARD], 1.0);
    assert_eq!(encoded[1].card_id, known_card(CARD_INTIMIDATE));
    assert_eq!(encoded[1].scalars[SLOT_HAS_CARD], 1.0);

    // ManaSourceSelect encodes each payment's colored source
    state.players[0].pending.active = Some(make_choice(
        vec![CardEffect::Noop, CardEffect::Noop],
        ChoiceResolution::ManaSourceSelect {
            payments: vec![
                CardManaPayment::Single(CardManaSource::Spend(ManaSourceInfo {
                    source_type: ManaSourceType::Token,
                    color: ManaColor::Gold,
                    die_id: None,
                })),
                CardManaPayment::Single(CardManaSource::Spend(ManaSourceInfo {
                    source_type: ManaSourceType::Crystal,
                    color: ManaColor::Green,
                    die_id: None,
                })),
            ],
            effect: CardEffect::GainMove { amount: 4 },
            basic: false,
            target_color: None,
        },
    ));
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let encoded = encode_actions(&state, 0, &legal.actions);
    assert_eq!(encoded[0].scalars[SLOT_MANA_COLOR_GOLD], 1.0);
    assert_eq!(encoded[1].scalars[SLOT_MANA_COLOR_GREEN], 1.0);

    // ManaClaimModeSelect encodes burst (3) vs sustained (1) + color
    state.players[0].pending.active = Some(make_choice(
        vec![CardEffect::Noop, CardEffect::Noop],
        ChoiceResolution::ManaClaimModeSelect {
            die_id: SourceDieId::from(DIE_0),
            color: BasicManaColor::White,
            with_curse: false,
        },
    ));
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let encoded = encode_actions(&state, 0, &legal.actions);
    assert_eq!(encoded[0].scalars[SLOT_MANA_COLOR_WHITE], 1.0);
    assert_eq!(encoded[0].scalars[SLOT_AMOUNT], scale(3.0, 10.0));
    assert_eq!(encoded[1].scalars[SLOT_MANA_COLOR_WHITE], 1.0);
    assert_eq!(encoded[1].scalars[SLOT_AMOUNT], scale(1.0, 10.0));

    // InvocationDiscard encodes both card_id and mana_color
    state.players[0].pending.active = Some(make_choice(
        vec![CardEffect::Noop, CardEffect::Noop],
        ChoiceResolution::InvocationDiscard {
            options: vec![
                InvocationOption {
                    card_id: CardId::from(CARD_WOUND),
                    is_wound: true,
                    mana_color: ManaColor::Black,
                },
                InvocationOption {
                    card_id: CardId::from(CARD_MARCH),
                    is_wound: false,
                    mana_color: ManaColor::Red,
                },
            ],
        },
    ));
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let encoded = encode_actions(&state, 0, &legal.actions);
    assert_eq!(encoded[0].card_id, known_card(CARD_WOUND));
    assert_eq!(encoded[0].scalars[SLOT_HAS_CARD], 1.0);
    assert_eq!(encoded[0].scalars[SLOT_MANA_COLOR_BLACK], 1.0);
    assert_eq!(encoded[1].card_id, known_card(CARD_MARCH));
    assert_eq!(encoded[1].scalars[SLOT_HAS_CARD], 1.0);
    assert_eq!(encoded[1].scalars[SLOT_MANA_COLOR_RED], 1.0);
}

#[test]
fn mysterious_box_peaceful_moment_and_specialized_choices_encode_exhaustively() {
    let mut state = setup_base_state();
    state.players[0].units.push(make_unit(
        UNIT_INST_0,
        UNIT_PEASANTS,
        1,
        UnitState::Spent,
        true,
    ));
    state.players[0].units.push(make_unit(
        UNIT_INST_1,
        UNIT_FIRE_MAGES,
        3,
        UnitState::Ready,
        true,
    ));

    // PeacefulMomentConversion: Done, HealWound, RefreshUnit, HealUnit
    state.players[0].pending.active = Some(make_choice(
        vec![
            CardEffect::Noop,
            CardEffect::Noop,
            CardEffect::Noop,
            CardEffect::Noop,
        ],
        ChoiceResolution::PeacefulMomentConversion {
            influence_remaining: 6,
            allow_refresh: true,
            refreshed: false,
            option_map: vec![
                PeacefulMomentOption::Done,
                PeacefulMomentOption::HealWound,
                PeacefulMomentOption::RefreshUnit { unit_index: 0 },
                PeacefulMomentOption::HealUnit { unit_index: 1 },
            ],
        },
    ));
    let undo = UndoStack::new();
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let encoded = encode_actions(&state, 0, &legal.actions);
    assert_eq!(encoded[0].unit_id, 0);
    assert_eq!(encoded[0].scalars[SLOT_IS_END], 1.0);
    assert_eq!(encoded[1].scalars[SLOT_AMOUNT], scale(1.0, 10.0));
    assert_eq!(encoded[2].unit_id, known_unit(UNIT_PEASANTS));
    assert_eq!(encoded[2].scalars[SLOT_HAS_UNIT], 1.0);
    assert_eq!(encoded[2].scalars[SLOT_AMOUNT], 0.0);
    assert_eq!(encoded[3].unit_id, known_unit(UNIT_FIRE_MAGES));
    assert_eq!(encoded[3].scalars[SLOT_HAS_UNIT], 1.0);
    assert_eq!(encoded[3].scalars[SLOT_AMOUNT], scale(1.0, 10.0));

    // MysteriousBoxUse via live PlayCardBasic -> EffectQueue producer:
    // Ruby Ring's basic/powered effects are wrapped in Compound([effect, GainFame(1)]),
    // and Skip (option 2) leaves the revealed artifact unused (no card target).
    let mut box_state = setup_base_state();
    box_state.players[0].hand = vec![CardId::from(CARD_MYSTERIOUS_BOX)];
    box_state.offers.artifacts.clear();
    box_state.decks.artifact_deck = vec![CardId::from(CARD_RUBY_RING)];
    box_state.decks.artifact_deck_initialized = true;
    let mut box_undo = UndoStack::new();
    let box_legal = enumerate_legal_actions_with_undo(&box_state, 0, &box_undo);
    let play_box = LegalAction::PlayCardBasic {
        hand_index: 0,
        card_id: CardId::from(CARD_MYSTERIOUS_BOX),
    };
    assert!(box_legal.actions.contains(&play_box));
    apply_legal_action(&mut box_state, &mut box_undo, 0, &play_box, box_legal.epoch).unwrap();

    let box_choice_legal = enumerate_legal_actions_with_undo(&box_state, 0, &box_undo);
    let box_resolve_actions: Vec<_> = box_choice_legal
        .actions
        .iter()
        .filter(|a| matches!(a, LegalAction::ResolveChoice { .. }))
        .cloned()
        .collect();
    assert_eq!(box_resolve_actions.len(), 3);
    let encoded = encode_actions(&box_state, 0, &box_resolve_actions);
    // Option 0: Basic (Compound unpacking exposes Ruby Ring's inner Red mana/crystal)
    assert_eq!(encoded[0].card_id, known_card(CARD_RUBY_RING));
    assert_eq!(encoded[0].scalars[SLOT_HAS_CARD], 1.0);
    assert_eq!(encoded[0].scalars[SLOT_IS_BASIC], 1.0);
    assert_eq!(encoded[0].scalars[SLOT_IS_POWERED], 0.0);
    assert_eq!(encoded[0].scalars[SLOT_IS_END], 0.0);
    assert_eq!(encoded[0].scalars[SLOT_MANA_COLOR_RED], 1.0);
    // Option 1: Powered
    assert_eq!(encoded[1].card_id, known_card(CARD_RUBY_RING));
    assert_eq!(encoded[1].scalars[SLOT_HAS_CARD], 1.0);
    assert_eq!(encoded[1].scalars[SLOT_IS_POWERED], 1.0);
    assert_eq!(encoded[1].scalars[SLOT_IS_BASIC], 0.0);
    assert_eq!(encoded[1].scalars[SLOT_IS_END], 0.0);
    // Option 2: Skip (not a card target)
    assert_eq!(encoded[2].card_id, 0);
    assert_eq!(encoded[2].scalars[SLOT_HAS_CARD], 0.0);
    assert_eq!(encoded[2].scalars[SLOT_IS_BASIC], 0.0);
    assert_eq!(encoded[2].scalars[SLOT_IS_POWERED], 0.0);
    assert_eq!(encoded[2].scalars[SLOT_IS_END], 1.0);

    // EnemyAttackIndex (Curse / Nature's Vengeance) on Elemental Priests (Fire 3 at idx 0, Ice 3 at idx 1)
    state.combat = Some(Box::new(CombatState {
        phase: CombatPhase::RangedSiege,
        enemies: vec![make_combat_enemy(
            ENEMY_INST_0,
            ENEMY_ELEMENTAL_PRIESTS,
            false,
        )],
        ..CombatState::default()
    }));
    for target in [
        mk_types::pending::EnemyAttackIndexTarget::Curse,
        mk_types::pending::EnemyAttackIndexTarget::NaturesVengeance { is_return: false },
        mk_types::pending::EnemyAttackIndexTarget::WolfsHowl,
        mk_types::pending::EnemyAttackIndexTarget::SelectEnemyAttackReduction {
            amount: -2,
            minimum: 0,
            unit_index: None,
        },
    ] {
        state.players[0].pending.active = Some(make_choice(
            vec![CardEffect::Noop, CardEffect::Noop],
            ChoiceResolution::EnemyAttackIndex {
                enemy_instance_id: ENEMY_INST_0.to_string(),
                target,
            },
        ));
        let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
        let encoded = encode_actions(&state, 0, &legal.actions);
        assert_eq!(
            encoded[0].enemy_id,
            known_enemy(ENEMY_ELEMENTAL_PRIESTS)
        );
        assert_eq!(encoded[0].scalars[SLOT_HAS_ENEMY_TARGET], 1.0);
        assert_eq!(encoded[0].scalars[SLOT_ENEMY_ATTACK], scale(3.0, 10.0));
        assert_eq!(encoded[0].scalars[SLOT_ELEMENT_FIRE], 1.0);
        assert_eq!(encoded[1].scalars[SLOT_HAS_ENEMY_TARGET], 1.0);
        assert_eq!(encoded[1].scalars[SLOT_ENEMY_ATTACK], scale(3.0, 10.0));
        assert_eq!(encoded[1].scalars[SLOT_ELEMENT_ICE], 1.0);
    }

    for resolution in [
        ChoiceResolution::WolfsHowlArmorTarget {
            eligible_enemy_ids: vec![ENEMY_INST_0.to_string()],
        },
        ChoiceResolution::WolfsHowlAttackTarget {
            eligible_enemy_ids: vec![ENEMY_INST_0.to_string()],
        },
    ] {
        state.players[0].pending.active = Some(make_choice(vec![CardEffect::Noop], resolution));
        let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
        let encoded = encode_actions(&state, 0, &legal.actions);
        assert_eq!(encoded[0].enemy_id, known_enemy(ENEMY_ELEMENTAL_PRIESTS));
        assert_eq!(encoded[0].scalars[SLOT_HAS_ENEMY_TARGET], 1.0);
    }

    // PuppetMasterMode: Keep sets SLOT_HAS_ENEMY_TARGET, Expend leaves it 0.
    state.players[0].pending.active = Some(make_choice(
        vec![CardEffect::Noop, CardEffect::Noop],
        ChoiceResolution::PuppetMasterMode,
    ));
    let encoded = encode_actions(
        &state,
        0,
        &[
            LegalAction::ResolveChoice { choice_index: 0 },
            LegalAction::ResolveChoice { choice_index: 1 },
        ],
    );
    assert_eq!(encoded[0].scalars[SLOT_HAS_ENEMY_TARGET], 1.0);
    assert_eq!(encoded[1].scalars[SLOT_HAS_ENEMY_TARGET], 0.0);

    // PuppetMasterKeepSelect encodes enemy_id + attack + armor from keepable_enemy_tokens.
    state.players[0].keepable_enemy_tokens.push(KeptEnemyToken {
        enemy_id: EnemyId::from(ENEMY_MINOTAUR),
        token_id: None,
        name: "Minotaur".to_string(),
        attack: 5,
        attack_element: Element::Physical,
        armor: 5,
    });
    state.players[0].pending.active = Some(make_choice(
        vec![CardEffect::Noop],
        ChoiceResolution::PuppetMasterKeepSelect {
            token_indices: vec![0],
        },
    ));
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let encoded = encode_actions(&state, 0, &legal.actions);
    assert_eq!(encoded[0].enemy_id, known_enemy(ENEMY_MINOTAUR));
    assert_eq!(encoded[0].scalars[SLOT_HAS_ENEMY_TARGET], 1.0);
    assert_eq!(encoded[0].scalars[SLOT_ENEMY_ATTACK], scale(3.0, 10.0));
    assert_eq!(encoded[0].scalars[SLOT_ENEMY_ARMOR], scale(5.0, 20.0));

    // Multi-attack enemy with def.attack == 0 (Hydra 2/2/2) encodes halved sum 3 matching expend.
    state.players[0].keepable_enemy_tokens = vec![KeptEnemyToken {
        enemy_id: EnemyId::from(ENEMY_HYDRA),
        token_id: None,
        name: "Hydra".to_string(),
        attack: 0,
        attack_element: Element::Physical,
        armor: 6,
    }];
    state.players[0].pending.active = Some(make_choice(
        vec![CardEffect::Noop],
        ChoiceResolution::PuppetMasterKeepSelect {
            token_indices: vec![0],
        },
    ));
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let encoded = encode_actions(&state, 0, &legal.actions);
    assert_eq!(encoded[0].enemy_id, known_enemy(ENEMY_HYDRA));
    assert_eq!(encoded[0].scalars[SLOT_ENEMY_ATTACK], scale(3.0, 10.0));
    assert_eq!(encoded[0].scalars[SLOT_ENEMY_ARMOR], scale(6.0, 20.0));

    // PuppetMasterSelectToken encodes enemy_id + halved attack matching expend + armor
    state.players[0].kept_enemy_tokens.push(KeptEnemyToken {
        enemy_id: EnemyId::from(ENEMY_MINOTAUR),
        token_id: None,
        name: "Minotaur".to_string(),
        attack: 5,
        attack_element: Element::Physical,
        armor: 5,
    });
    state.players[0].pending.active = Some(make_choice(
        vec![CardEffect::Noop],
        ChoiceResolution::PuppetMasterSelectToken {
            token_indices: vec![0],
        },
    ));
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let encoded = encode_actions(&state, 0, &legal.actions);
    assert_eq!(encoded[0].enemy_id, known_enemy(ENEMY_MINOTAUR));
    assert_eq!(encoded[0].scalars[SLOT_HAS_ENEMY_TARGET], 1.0);
    assert_eq!(encoded[0].scalars[SLOT_ENEMY_ATTACK], scale(3.0, 10.0));
    assert_eq!(encoded[0].scalars[SLOT_ENEMY_ARMOR], scale(5.0, 20.0));

    // ShapeshiftTypeSelect derives target types and summary metadata from card_id
    // (single-leaf March -> [Attack, Block], max_amount 4, element Physical).
    state.players[0].pending.active = Some(make_choice(
        vec![CardEffect::Noop, CardEffect::Noop],
        ChoiceResolution::ShapeshiftTypeSelect {
            card_id: CardId::from(CARD_MARCH),
            hand_index: 0,
        },
    ));
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let encoded = encode_actions(&state, 0, &legal.actions);
    assert_eq!(encoded[0].scalars[SLOT_ATTACK_VALUE], scale(4.0, 10.0));
    assert_eq!(encoded[0].scalars[SLOT_AMOUNT], scale(4.0, 10.0));
    assert_eq!(encoded[0].scalars[SLOT_ELEMENT_PHYSICAL], 1.0);
    assert_eq!(encoded[1].scalars[SLOT_ATTACK_VALUE], 0.0);
    assert_eq!(encoded[1].scalars[SLOT_AMOUNT], scale(4.0, 10.0));
    assert_eq!(encoded[1].scalars[SLOT_ELEMENT_PHYSICAL], 1.0);

    // KnowYourPreyOption: NullifyAbility, RemoveResistance, ConvertElement
    state.players[0].pending.active = Some(make_choice(
        vec![CardEffect::Noop, CardEffect::Noop, CardEffect::Noop],
        ChoiceResolution::KnowYourPreyOption {
            enemy_instance_id: ENEMY_INST_0.to_string(),
            options: vec![
                KnowYourPreyApplyOption::NullifyAbility {
                    ability: EnemyAbilityType::Swift,
                },
                KnowYourPreyApplyOption::RemoveResistance {
                    element: ResistanceElement::Ice,
                },
                KnowYourPreyApplyOption::ConvertElement {
                    from: Element::Fire,
                    to: Element::Physical,
                    attack_index: Some(0),
                },
            ],
        },
    ));
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let encoded = encode_actions(&state, 0, &legal.actions);
    assert_eq!(encoded[0].scalars[SLOT_HAS_ENEMY_TARGET], 1.0);
    assert_eq!(encoded[1].scalars[SLOT_ELEMENT_ICE], 1.0);
    assert_eq!(encoded[2].scalars[SLOT_ELEMENT_PHYSICAL], 1.0);
}

#[test]
fn effect_driven_and_remaining_choice_resolutions_encode_cleanly() {
    let mut state = setup_base_state();
    let undo = UndoStack::new();

    // Standard (EffectDriven): option effects carry full signal
    state.players[0].pending.active = Some(make_choice(
        vec![
            CardEffect::GainAttack {
                amount: 3,
                combat_type: CombatType::Ranged,
                element: Element::Ice,
            },
            CardEffect::GainBlock {
                amount: 4,
                element: Element::Fire,
            },
        ],
        ChoiceResolution::Standard,
    ));
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let encoded = encode_actions(&state, 0, &legal.actions);
    assert_eq!(encoded[0].scalars[SLOT_AMOUNT], scale(3.0, 10.0));
    assert_eq!(encoded[0].scalars[SLOT_COMBAT_TYPE_RANGED], 1.0);
    assert_eq!(encoded[0].scalars[SLOT_ELEMENT_ICE], 1.0);
    assert_eq!(encoded[1].scalars[SLOT_AMOUNT], scale(4.0, 10.0));
    assert_eq!(encoded[1].scalars[SLOT_ELEMENT_FIRE], 1.0);

    // PureMagicConsume + ManaBoltTokenSelect + SacrificePairSelect + RegenerateMana + PolarizationConvert
    state.players[0].pending.active = Some(make_choice(
        vec![CardEffect::GainMove { amount: 4 }],
        ChoiceResolution::PureMagicConsume {
            token_colors: vec![ManaColor::Green],
        },
    ));
    let encoded = encode_actions(&state, 0, &[LegalAction::ResolveChoice { choice_index: 0 }]);
    assert_eq!(encoded[0].scalars[SLOT_MANA_COLOR_GREEN], 1.0);
    assert_eq!(encoded[0].scalars[SLOT_AMOUNT], scale(4.0, 10.0));

    state.players[0].pending.active = Some(make_choice(
        vec![CardEffect::GainAttack {
            amount: 5,
            combat_type: CombatType::Ranged,
            element: Element::Ice,
        }],
        ChoiceResolution::ManaBoltTokenSelect {
            token_options: vec![(ManaColor::Blue, CombatType::Ranged, AttackElement::Ice, 5)],
        },
    ));
    let encoded = encode_actions(&state, 0, &[LegalAction::ResolveChoice { choice_index: 0 }]);
    assert_eq!(encoded[0].scalars[SLOT_MANA_COLOR_BLUE], 1.0);
    assert_eq!(encoded[0].scalars[SLOT_AMOUNT], scale(5.0, 10.0));
    assert_eq!(encoded[0].scalars[SLOT_COMBAT_TYPE_RANGED], 1.0);
    assert_eq!(encoded[0].scalars[SLOT_ELEMENT_ICE], 1.0);

    state.players[0].pending.active = Some(make_choice(
        vec![CardEffect::GainAttack {
            amount: 6,
            combat_type: CombatType::Siege,
            element: Element::ColdFire,
        }],
        ChoiceResolution::SacrificePairSelect {
            pair_options: vec![(
                BasicManaColor::Red,
                BasicManaColor::Blue,
                CombatType::Siege,
                AttackElement::ColdFire,
                6,
                1,
            )],
        },
    ));
    let encoded = encode_actions(&state, 0, &[LegalAction::ResolveChoice { choice_index: 0 }]);
    assert_eq!(encoded[0].scalars[SLOT_MANA_COLOR_RED], 1.0);
    assert_eq!(encoded[0].scalars[SLOT_COMBAT_TYPE_SIEGE], 1.0);
    assert_eq!(encoded[0].scalars[SLOT_ELEMENT_COLD_FIRE], 1.0);

    state.players[0].pending.active = Some(make_choice(
        vec![CardEffect::Noop],
        ChoiceResolution::RegenerateMana {
            sources: vec![RegenerateManaSource::Crystal(BasicManaColor::White)],
            bonus_color: BasicManaColor::Red,
        },
    ));
    let encoded = encode_actions(&state, 0, &[LegalAction::ResolveChoice { choice_index: 0 }]);
    assert_eq!(encoded[0].scalars[SLOT_MANA_COLOR_WHITE], 1.0);

    state.players[0].pending.active = Some(make_choice(
        vec![CardEffect::Noop],
        ChoiceResolution::PolarizationConvert {
            options: vec![PolarizationOption {
                source_type: PolarizationSourceType::Token,
                source_color: ManaColor::Gold,
                target_color: ManaColor::Black,
                die_id: None,
                token_index: Some(0),
                cannot_power_spells: false,
                is_immediate_spend: false,
            }],
        },
    ));
    let encoded = encode_actions(&state, 0, &[LegalAction::ResolveChoice { choice_index: 0 }]);
    assert_eq!(encoded[0].scalars[SLOT_MANA_COLOR_GOLD], 1.0);

    // SecretWaysLake, RitualOfPainDiscard, BloodPoweredWoundSelect, CurseMode, PuppetMasterUseMode, CallToArmsAbilitySelect
    state.players[0].pending.active = Some(make_choice(
        vec![CardEffect::Noop, CardEffect::Noop],
        ChoiceResolution::SecretWaysLake,
    ));
    let encoded = encode_actions(
        &state,
        0,
        &[
            LegalAction::ResolveChoice { choice_index: 0 },
            LegalAction::ResolveChoice { choice_index: 1 },
        ],
    );
    assert_eq!(encoded[0].scalars[SLOT_MANA_COLOR_BLUE], 0.0);
    assert_eq!(encoded[1].scalars[SLOT_MANA_COLOR_BLUE], 1.0);

    state.players[0].pending.active = Some(make_choice(
        vec![CardEffect::Noop, CardEffect::Noop, CardEffect::Noop],
        ChoiceResolution::RitualOfPainDiscard { max_wounds: 2 },
    ));
    let encoded = encode_actions(
        &state,
        0,
        &[
            LegalAction::ResolveChoice { choice_index: 0 },
            LegalAction::ResolveChoice { choice_index: 2 },
        ],
    );
    assert_eq!(encoded[0].scalars[SLOT_AMOUNT], 0.0);
    assert_eq!(encoded[1].scalars[SLOT_AMOUNT], scale(2.0, 5.0));

    state.players[0].pending.active = Some(make_choice(
        vec![CardEffect::Noop, CardEffect::Noop],
        ChoiceResolution::BloodPoweredWoundSelect,
    ));
    let encoded = encode_actions(
        &state,
        0,
        &[
            LegalAction::ResolveChoice { choice_index: 0 },
            LegalAction::ResolveChoice { choice_index: 1 },
        ],
    );
    assert_eq!(encoded[0].scalars[SLOT_AMOUNT], 0.0);
    assert_eq!(encoded[1].scalars[SLOT_AMOUNT], scale(1.0, 2.0));

    state.players[0].pending.active = Some(make_choice(
        vec![CardEffect::Noop, CardEffect::Noop],
        ChoiceResolution::CurseMode {
            enemy_instance_id: ENEMY_INST_0.to_string(),
            has_arcane_immunity: false,
            has_multi_attack: false,
        },
    ));
    let encoded = encode_actions(
        &state,
        0,
        &[
            LegalAction::ResolveChoice { choice_index: 0 },
            LegalAction::ResolveChoice { choice_index: 1 },
        ],
    );
    assert_eq!(encoded[0].scalars[SLOT_ATTACK_VALUE], scale(1.0, 10.0));
    assert_eq!(encoded[1].scalars[SLOT_ENEMY_ARMOR], scale(1.0, 20.0));

    state.players[0].pending.active = Some(make_choice(
        vec![CardEffect::Noop, CardEffect::Noop],
        ChoiceResolution::PuppetMasterUseMode {
            token_index: 0,
            allow_attack: true,
            allow_block: true,
            attack_elements: mk_types::state::ElementalValues {
                fire: 4,
                ..Default::default()
            },
            block_value: 5,
            block_element: Element::Ice,
        },
    ));
    let encoded = encode_actions(
        &state,
        0,
        &[
            LegalAction::ResolveChoice { choice_index: 0 },
            LegalAction::ResolveChoice { choice_index: 1 },
        ],
    );
    assert_eq!(encoded[0].scalars[SLOT_ATTACK_VALUE], scale(4.0, 10.0));
    assert_eq!(encoded[0].scalars[SLOT_ELEMENT_FIRE], 1.0);
    assert_eq!(encoded[1].scalars[SLOT_AMOUNT], scale(5.0, 10.0));
    assert_eq!(encoded[1].scalars[SLOT_ELEMENT_ICE], 1.0);

    // Multi-element PuppetMasterUseMode (e.g., Elemental Priests: 2 Fire + 2 Ice) sets both bits.
    state.players[0].pending.active = Some(make_choice(
        vec![CardEffect::Noop],
        ChoiceResolution::PuppetMasterUseMode {
            token_index: 0,
            allow_attack: true,
            allow_block: false,
            attack_elements: mk_types::state::ElementalValues {
                fire: 2,
                ice: 2,
                ..Default::default()
            },
            block_value: 2,
            block_element: Element::ColdFire,
        },
    ));
    let encoded = encode_actions(&state, 0, &[LegalAction::ResolveChoice { choice_index: 0 }]);
    assert_eq!(encoded[0].scalars[SLOT_ATTACK_VALUE], scale(4.0, 10.0));
    assert_eq!(encoded[0].scalars[SLOT_ELEMENT_FIRE], 1.0);
    assert_eq!(encoded[0].scalars[SLOT_ELEMENT_ICE], 1.0);
    assert_eq!(encoded[0].scalars[SLOT_ELEMENT_COLD_FIRE], 0.0);

    state.players[0].pending.active = Some(make_choice(
        vec![CardEffect::Noop],
        ChoiceResolution::CallToArmsAbilitySelect {
            unit_id: UnitId::from(UNIT_PEASANTS),
            // Peasants' fourth ability is Move 2.
            ability_indices: vec![3],
        },
    ));
    let encoded = encode_actions(&state, 0, &[LegalAction::ResolveChoice { choice_index: 0 }]);
    assert_eq!(encoded[0].scalars[SLOT_MOVE_VALUE], scale(2.0, 10.0));
    assert_eq!(encoded[0].scalars[SLOT_AMOUNT], scale(2.0, 10.0));
    assert_eq!(encoded[0].scalars[SLOT_HAS_UNIT], 1.0);

    state.players[0].pending.active = Some(make_choice(
        vec![CardEffect::Noop],
        ChoiceResolution::ShapeshiftCardSelect {
            options: vec![ShapeshiftCardOption {
                hand_index: 0,
                card_id: CardId::from(CARD_RAGE),
            }],
        },
    ));
    let encoded = encode_actions(&state, 0, &[LegalAction::ResolveChoice { choice_index: 0 }]);
    assert_eq!(encoded[0].card_id, known_card(CARD_RAGE));
    assert_eq!(encoded[0].scalars[SLOT_HAS_CARD], 1.0);

    state.players[0].hand = vec![CardId::from(CARD_RAGE)];
    state.players[0].pending.active = Some(make_choice(
        vec![CardEffect::Noop],
        ChoiceResolution::MagicTalentDiscardSelect {
            eligible_hand_indices: vec![0],
        },
    ));
    let encoded = encode_actions(&state, 0, &[LegalAction::ResolveChoice { choice_index: 0 }]);
    assert_eq!(encoded[0].card_id, known_card(CARD_RAGE));
    assert_eq!(encoded[0].scalars[SLOT_HAS_CARD], 1.0);
    assert_eq!(encoded[0].scalars[SLOT_MANA_COLOR_RED], 1.0);

    state.players[0].pending.active = Some(make_choice(
        vec![CardEffect::Noop, CardEffect::Noop],
        ChoiceResolution::MagicTalentSpellSelect {
            spell_entries: vec![
                mk_types::pending::MagicTalentSpellEntry {
                    offer_index: 0,
                    spell_id: CardId::from(CARD_FIREBALL),
                    spell_color: BasicManaColor::Red,
                    mode: mk_types::pending::EffectMode::Basic,
                },
                mk_types::pending::MagicTalentSpellEntry {
                    offer_index: 0,
                    spell_id: CardId::from(CARD_FIREBALL),
                    spell_color: BasicManaColor::Red,
                    mode: mk_types::pending::EffectMode::Powered,
                },
            ],
        },
    ));
    let encoded = encode_actions(
        &state,
        0,
        &[
            LegalAction::ResolveChoice { choice_index: 0 },
            LegalAction::ResolveChoice { choice_index: 1 },
        ],
    );
    assert_eq!(encoded[0].card_id, known_card(CARD_FIREBALL));
    assert_eq!(encoded[0].scalars[SLOT_HAS_CARD], 1.0);
    assert_eq!(encoded[0].scalars[SLOT_MANA_COLOR_RED], 1.0);
    assert_eq!(encoded[0].scalars[SLOT_IS_BASIC], 1.0);
    assert_eq!(encoded[0].scalars[SLOT_IS_POWERED], 0.0);
    assert_eq!(encoded[1].card_id, known_card(CARD_FIREBALL));
    assert_eq!(encoded[1].scalars[SLOT_HAS_CARD], 1.0);
    assert_eq!(encoded[1].scalars[SLOT_MANA_COLOR_RED], 1.0);
    assert_eq!(encoded[1].scalars[SLOT_IS_BASIC], 0.0);
    assert_eq!(encoded[1].scalars[SLOT_IS_POWERED], 1.0);
}

#[test]
fn non_choice_resolve_choice_pendings_encode_via_shared_descriptor() {
    let mut state = setup_base_state();
    state.players[0].position = Some(HexCoord::new(0, 0));
    state.players[0].units.push(make_unit(
        UNIT_INST_0,
        UNIT_FIRE_MAGES,
        3,
        UnitState::Ready,
        false,
    ));
    state.combat = Some(Box::new(CombatState {
        phase: CombatPhase::RangedSiege,
        enemies: vec![make_combat_enemy(ENEMY_INST_0, ENEMY_PROWLERS, false)],
        ..CombatState::default()
    }));
    let undo = UndoStack::new();

    // DeepMineChoice
    state.players[0].pending.active = Some(ActivePending::DeepMineChoice {
        colors: [BasicManaColor::Blue, BasicManaColor::Green]
            .into_iter()
            .collect(),
    });
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let encoded = encode_actions(&state, 0, &legal.actions);
    assert_eq!(encoded[0].scalars[SLOT_MANA_COLOR_BLUE], 1.0);
    assert_eq!(encoded[1].scalars[SLOT_MANA_COLOR_GREEN], 1.0);

    // SourceOpeningDieChoice
    const SO_DIE_RED: &str = "so_die_red";
    const SO_DIE_WHITE: &str = "so_die_white";
    state.players[0].pending.active = Some(ActivePending::SourceOpeningDieChoice {
        owner_id: state.players[0].id.clone(),
        options: [
            mk_types::pending::SourceOpeningDieOption {
                die_id: SourceDieId::from(SO_DIE_RED),
                color: BasicManaColor::Red,
            },
            mk_types::pending::SourceOpeningDieOption {
                die_id: SourceDieId::from(SO_DIE_WHITE),
                color: BasicManaColor::White,
            },
        ]
        .into_iter()
        .collect(),
    });
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let encoded = encode_actions(&state, 0, &legal.actions);
    assert_eq!(encoded[0].scalars[SLOT_MANA_COLOR_RED], 1.0);
    assert_eq!(encoded[1].scalars[SLOT_MANA_COLOR_WHITE], 1.0);

    // SelectCombatEnemy
    state.players[0].pending.active = Some(ActivePending::SelectCombatEnemy {
        unit_instance_id: None,
        card_id: None,
        unit_mana_cost: None,
        eligible_enemy_ids: vec![ENEMY_INST_0.to_string()],
        template: SelectEnemyTemplate::new(),
        continuation: Vec::new(),
    });
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let encoded = encode_actions(&state, 0, &legal.actions);
    assert_eq!(encoded[0].enemy_id, known_enemy(ENEMY_PROWLERS));
    assert_eq!(encoded[0].scalars[SLOT_HAS_ENEMY_TARGET], 1.0);

    // UnitAbilityChoice — phase-independent options (RangedSiege)
    state.players[0].pending.active = Some(ActivePending::UnitAbilityChoice {
        unit_instance_id: UnitInstanceId::from(UNIT_INST_0),
        wound_self: false,
        remaining_choices: 0,
        options: vec![
            UnitAbilityChoiceOption::GainMove { value: 2 },
            UnitAbilityChoiceOption::GainInfluence { value: 3 },
            UnitAbilityChoiceOption::GainManaToken {
                color: BasicManaColor::White,
            },
            UnitAbilityChoiceOption::TransformAttacksToColdFire,
            UnitAbilityChoiceOption::AddSiegeToAllAttacks,
            UnitAbilityChoiceOption::ScoutPeekHex {
                coord: HexCoord::new(2, -1),
                enemy_index: 0,
                fame_bonus: 1,
            },
            UnitAbilityChoiceOption::ScoutPeekPile {
                color: EnemyColor::Green,
                fame_bonus: 1,
            },
        ],
    });
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let encoded = encode_actions(&state, 0, &legal.actions);
    assert_eq!(encoded.len(), 7);
    for af in &encoded {
        assert_eq!(af.unit_id, known_unit(UNIT_FIRE_MAGES));
        assert_eq!(af.scalars[SLOT_HAS_UNIT], 1.0);
    }
    assert_eq!(encoded[0].scalars[SLOT_MOVE_VALUE], scale(2.0, 10.0));
    assert_eq!(encoded[1].scalars[SLOT_AMOUNT], scale(3.0, 10.0));
    assert_eq!(encoded[2].scalars[SLOT_MANA_COLOR_WHITE], 1.0);
    assert_eq!(encoded[3].scalars[SLOT_ELEMENT_COLD_FIRE], 1.0);
    assert_eq!(encoded[4].scalars[SLOT_COMBAT_TYPE_SIEGE], 1.0);
    assert_eq!(encoded[5].scalars[SLOT_TARGET_DQ], scale(2.0, 10.0));
    assert_eq!(encoded[5].scalars[SLOT_TARGET_DR], scale(-1.0, 10.0));

    // UnitAbilityChoice — phase-gated Attack / Block / ColdFire Attack / ColdFire Block options
    state.players[0].pending.active = Some(ActivePending::UnitAbilityChoice {
        unit_instance_id: UnitInstanceId::from(UNIT_INST_0),
        wound_self: false,
        remaining_choices: 0,
        options: vec![
            UnitAbilityChoiceOption::GainAttack {
                value: 4,
                element: Element::Fire,
            },
            UnitAbilityChoiceOption::GainBlock {
                value: 3,
                element: Element::Ice,
            },
            UnitAbilityChoiceOption::GainColdFireAttack {
                value: 5,
                mana_cost: AltemMagesManaScaling::Free,
            },
            UnitAbilityChoiceOption::GainColdFireAttack {
                value: 7,
                mana_cost: AltemMagesManaScaling::Blue,
            },
            UnitAbilityChoiceOption::GainColdFireAttack {
                value: 7,
                mana_cost: AltemMagesManaScaling::Red,
            },
            UnitAbilityChoiceOption::GainColdFireBlock {
                value: 9,
                mana_cost: AltemMagesManaScaling::Both,
            },
        ],
    });
    state.combat.as_mut().unwrap().phase = CombatPhase::Attack;
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let encoded = encode_actions(&state, 0, &legal.actions);
    assert_eq!(encoded.len(), 4);
    for af in &encoded {
        assert_eq!(af.unit_id, known_unit(UNIT_FIRE_MAGES));
        assert_eq!(af.scalars[SLOT_HAS_UNIT], 1.0);
    }
    assert_eq!(encoded[0].scalars[SLOT_ATTACK_VALUE], scale(4.0, 10.0));
    assert_eq!(encoded[0].scalars[SLOT_COMBAT_TYPE_MELEE], 1.0);
    assert_eq!(encoded[0].scalars[SLOT_ELEMENT_FIRE], 1.0);
    // Altem Mages ColdFire Attack tiers: Free vs Blue vs Red must be distinct
    assert_eq!(encoded[1].scalars[SLOT_ATTACK_VALUE], scale(5.0, 10.0));
    assert_eq!(encoded[1].scalars[SLOT_ELEMENT_COLD_FIRE], 1.0);
    assert_eq!(encoded[1].scalars[SLOT_NUM_MANA], 0.0);
    assert_eq!(encoded[1].scalars[SLOT_MANA_COLOR_BLUE], 0.0);
    assert_eq!(encoded[1].scalars[SLOT_MANA_COLOR_RED], 0.0);

    assert_eq!(encoded[2].scalars[SLOT_ATTACK_VALUE], scale(7.0, 10.0));
    assert_eq!(encoded[2].scalars[SLOT_ELEMENT_COLD_FIRE], 1.0);
    assert_eq!(encoded[2].scalars[SLOT_NUM_MANA], scale(1.0, 5.0));
    assert_eq!(encoded[2].scalars[SLOT_MANA_COLOR_BLUE], 1.0);
    assert_eq!(encoded[2].scalars[SLOT_MANA_COLOR_RED], 0.0);

    assert_eq!(encoded[3].scalars[SLOT_ATTACK_VALUE], scale(7.0, 10.0));
    assert_eq!(encoded[3].scalars[SLOT_ELEMENT_COLD_FIRE], 1.0);
    assert_eq!(encoded[3].scalars[SLOT_NUM_MANA], scale(1.0, 5.0));
    assert_eq!(encoded[3].scalars[SLOT_MANA_COLOR_BLUE], 0.0);
    assert_eq!(encoded[3].scalars[SLOT_MANA_COLOR_RED], 1.0);

    state.combat.as_mut().unwrap().phase = CombatPhase::Block;
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let encoded = encode_actions(&state, 0, &legal.actions);
    assert_eq!(encoded.len(), 2);
    for af in &encoded {
        assert_eq!(af.unit_id, known_unit(UNIT_FIRE_MAGES));
        assert_eq!(af.scalars[SLOT_HAS_UNIT], 1.0);
    }
    assert_eq!(encoded[0].scalars[SLOT_AMOUNT], scale(3.0, 10.0));
    assert_eq!(encoded[0].scalars[SLOT_ELEMENT_ICE], 1.0);
    // Altem Mages ColdFire Block Both tier
    assert_eq!(encoded[1].scalars[SLOT_AMOUNT], scale(9.0, 10.0));
    assert_eq!(encoded[1].scalars[SLOT_ELEMENT_COLD_FIRE], 1.0);
    assert_eq!(encoded[1].scalars[SLOT_NUM_MANA], scale(2.0, 5.0));
    assert_eq!(encoded[1].scalars[SLOT_MANA_COLOR_BLUE], 1.0);
    assert_eq!(encoded[1].scalars[SLOT_MANA_COLOR_RED], 1.0);
}

#[test]
fn golden_call_to_arms_ability_select_pins_all_31_units() {
    use mk_data::units::{
        get_unit, ELITE_UNIT_IDS, REGULAR_UNIT_IDS, UNIT_ALTEM_GUARDIANS, UNIT_ALTEM_MAGES,
        UNIT_AMOTEP_FREEZERS, UNIT_AMOTEP_GUNNERS, UNIT_CATAPULTS, UNIT_DELPHANA_MASTERS,
        UNIT_FIRE_GOLEMS, UNIT_FIRE_MAGES, UNIT_FORESTERS, UNIT_GUARDIAN_GOLEMS, UNIT_HERBALIST,
        UNIT_HEROES, UNIT_HERO_BLUE, UNIT_HERO_GREEN, UNIT_HERO_RED, UNIT_HERO_WHITE,
        UNIT_ICE_GOLEMS, UNIT_ICE_MAGES, UNIT_ILLUSIONISTS, UNIT_MAGIC_FAMILIARS,
        UNIT_NORTHERN_MONKS, UNIT_PEASANTS, UNIT_RED_CAPE_MONKS, UNIT_SAVAGE_MONKS, UNIT_SCOUTS,
        UNIT_SHOCKTROOPS, UNIT_SORCERERS, UNIT_THUGS, UNIT_UTEM_CROSSBOWMEN, UNIT_UTEM_GUARDSMEN,
        UNIT_UTEM_SWORDSMEN,
    };

    #[derive(Clone, Copy)]
    enum ExpectedSlot {
        Atk(u32, CombatType, Element, bool),
        Blk(u32, Element, bool),
        Mov(u32, bool),
        Inf(u32, bool),
        Heal(u32, bool),
        Zero(bool),
    }

    use CombatType::{Melee, Ranged, Siege};
    use Element::{ColdFire, Fire, Ice, Physical};
    use ExpectedSlot::{Atk, Blk, Heal, Inf, Mov, Zero};

    let expected_units: &[(&str, &[ExpectedSlot])] = &[
        // Regular (15)
        (
            UNIT_PEASANTS,
            &[
                Atk(2, Melee, Physical, false),
                Blk(2, Physical, false),
                Inf(2, false),
                Mov(2, false),
            ],
        ),
        (UNIT_FORESTERS, &[Blk(3, Physical, false), Mov(2, false)]),
        (UNIT_HERBALIST, &[Heal(2, true), Zero(false), Zero(false)]),
        (
            UNIT_SCOUTS,
            &[Atk(1, Siege, Physical, false), Zero(false), Mov(2, false)],
        ),
        (
            UNIT_THUGS,
            &[
                Blk(3, Physical, false),
                Atk(3, Melee, Physical, false),
                Inf(4, false),
            ],
        ),
        (
            UNIT_UTEM_CROSSBOWMEN,
            &[
                Atk(3, Melee, Physical, false),
                Blk(3, Physical, false),
                Atk(2, Ranged, Physical, false),
            ],
        ),
        (
            UNIT_UTEM_GUARDSMEN,
            &[Atk(2, Melee, Physical, false), Blk(4, Physical, false)],
        ),
        (
            UNIT_UTEM_SWORDSMEN,
            // Slot 2 is AttackOrBlockWoundSelf: OptimisticAttack 6 in combat_search, zero headline here.
            &[
                Atk(3, Melee, Physical, false),
                Blk(3, Physical, false),
                Zero(false),
            ],
        ),
        (
            UNIT_GUARDIAN_GOLEMS,
            &[
                Atk(2, Melee, Physical, false),
                Blk(2, Physical, false),
                Blk(4, Fire, true),
                Blk(4, Ice, true),
            ],
        ),
        (UNIT_ILLUSIONISTS, &[Inf(4, false), Zero(true), Zero(false)]),
        (
            UNIT_SHOCKTROOPS,
            &[Atk(1, Ranged, Physical, false), Zero(false), Zero(false)],
        ),
        (
            UNIT_RED_CAPE_MONKS,
            &[
                Atk(3, Melee, Physical, false),
                Blk(3, Physical, false),
                Atk(4, Melee, Fire, true),
                Blk(4, Fire, true),
            ],
        ),
        (
            UNIT_NORTHERN_MONKS,
            &[
                Atk(3, Melee, Physical, false),
                Blk(3, Physical, false),
                Atk(4, Melee, Ice, true),
                Blk(4, Ice, true),
            ],
        ),
        (
            UNIT_SAVAGE_MONKS,
            &[
                Atk(3, Melee, Physical, false),
                Blk(3, Physical, false),
                Atk(4, Siege, Physical, true),
            ],
        ),
        (
            UNIT_MAGIC_FAMILIARS,
            &[
                Atk(3, Melee, Physical, false),
                Blk(4, Physical, false),
                Zero(false),
                Heal(2, false),
            ],
        ),
        // Elite (16)
        (
            UNIT_FIRE_MAGES,
            &[
                Atk(3, Ranged, Fire, false),
                Atk(6, Melee, Fire, true),
                Blk(6, Fire, true),
                Zero(false),
            ],
        ),
        (
            UNIT_ICE_MAGES,
            &[
                Atk(4, Melee, Ice, false),
                Blk(4, Ice, false),
                Atk(4, Siege, Ice, true),
                Zero(false),
            ],
        ),
        (
            UNIT_FIRE_GOLEMS,
            &[
                Atk(3, Melee, Physical, false),
                Blk(3, Physical, false),
                Atk(4, Ranged, Fire, true),
            ],
        ),
        (
            UNIT_ICE_GOLEMS,
            &[
                Atk(3, Melee, Ice, false),
                Blk(3, Ice, false),
                Atk(6, Melee, Ice, true),
            ],
        ),
        (
            UNIT_SORCERERS,
            // Slots 1 & 2 have bundled_ranged_attack == 3: OptimisticAttack 3 in combat_search, zero headline here.
            &[Atk(3, Ranged, Physical, false), Zero(true), Zero(true)],
        ),
        (
            UNIT_CATAPULTS,
            &[
                Atk(3, Siege, Physical, false),
                Atk(5, Siege, Fire, true),
                Atk(5, Siege, Ice, true),
            ],
        ),
        (
            UNIT_AMOTEP_GUNNERS,
            &[
                Atk(5, Melee, Physical, false),
                Blk(5, Physical, false),
                Atk(6, Ranged, Fire, true),
            ],
        ),
        (
            UNIT_AMOTEP_FREEZERS,
            &[
                Atk(5, Melee, Physical, false),
                Blk(5, Physical, false),
                Zero(true),
            ],
        ),
        (
            UNIT_HEROES,
            &[
                Atk(5, Melee, Physical, false),
                Blk(5, Physical, false),
                Inf(5, false),
            ],
        ),
        (
            UNIT_HERO_BLUE,
            &[
                Atk(5, Melee, Physical, false),
                Blk(5, Physical, false),
                Inf(5, false),
                Blk(8, ColdFire, true),
            ],
        ),
        (
            UNIT_HERO_RED,
            &[
                Atk(5, Melee, Physical, false),
                Blk(5, Physical, false),
                Inf(5, false),
                Atk(6, Melee, ColdFire, true),
            ],
        ),
        (
            UNIT_HERO_GREEN,
            &[
                Atk(5, Melee, Physical, false),
                Blk(5, Physical, false),
                Inf(5, false),
                Heal(4, true),
            ],
        ),
        (
            UNIT_HERO_WHITE,
            &[
                Atk(5, Melee, Physical, false),
                Blk(5, Physical, false),
                Inf(5, false),
                Atk(7, Ranged, Physical, true),
            ],
        ),
        (
            UNIT_ALTEM_MAGES,
            // Slot 1 is AltemMagesColdFire: OptimisticAttack 9 in combat_search, zero headline here.
            &[Zero(false), Zero(false), Zero(false)],
        ),
        (
            UNIT_ALTEM_GUARDIANS,
            &[
                Atk(5, Melee, Physical, false),
                Blk(8, Physical, false),
                Zero(false),
            ],
        ),
        (
            UNIT_DELPHANA_MASTERS,
            &[Zero(true), Zero(true), Zero(true), Zero(true)],
        ),
    ];

    let all_ids: Vec<&str> = REGULAR_UNIT_IDS
        .iter()
        .chain(ELITE_UNIT_IDS.iter())
        .copied()
        .collect();
    assert_eq!(expected_units.len(), 31);
    assert_eq!(all_ids.len(), expected_units.len());

    let mut state = setup_base_state();
    for (unit_pos, &(unit_id, expected_slots)) in expected_units.iter().enumerate() {
        assert_eq!(all_ids[unit_pos], unit_id);
        let def = get_unit(unit_id).unwrap();
        assert_eq!(
            def.abilities.len(),
            expected_slots.len(),
            "slot count mismatch for '{unit_id}'"
        );

        let ability_indices: Vec<usize> = (0..def.abilities.len()).collect();
        state.players[0].pending.active = Some(make_choice(
            vec![CardEffect::Noop; def.abilities.len()],
            ChoiceResolution::CallToArmsAbilitySelect {
                unit_id: UnitId::from(unit_id),
                ability_indices,
            },
        ));
        let actions: Vec<LegalAction> = (0..def.abilities.len())
            .map(|choice_index| LegalAction::ResolveChoice { choice_index })
            .collect();
        let encoded = encode_actions(&state, 0, &actions);

        for (slot_idx, (&expected_slot, feat)) in expected_slots.iter().zip(encoded.iter()).enumerate() {
            assert_eq!(feat.unit_id, known_unit(unit_id), "{unit_id}[{slot_idx}] unit_id");
            let mut entries = vec![
                (SLOT_CHOICE_INDEX, scale(slot_idx as f32, 5.0)),
                (SLOT_HAS_UNIT, 1.0),
            ];
            let element_slot = |elem: Element| match elem {
                Physical => SLOT_ELEMENT_PHYSICAL,
                Fire => SLOT_ELEMENT_FIRE,
                Ice => SLOT_ELEMENT_ICE,
                ColdFire => SLOT_ELEMENT_COLD_FIRE,
            };
            let combat_type_slot = |ct: CombatType| match ct {
                Melee => SLOT_COMBAT_TYPE_MELEE,
                Ranged => SLOT_COMBAT_TYPE_RANGED,
                Siege => SLOT_COMBAT_TYPE_SIEGE,
            };
            let has_cost = match expected_slot {
                Atk(v, ct, elem, cost) => {
                    entries.push((SLOT_AMOUNT, scale(v as f32, 10.0)));
                    entries.push((SLOT_ATTACK_VALUE, scale(v as f32, 10.0)));
                    entries.push((combat_type_slot(ct), 1.0));
                    entries.push((element_slot(elem), 1.0));
                    cost
                }
                Blk(v, elem, cost) => {
                    entries.push((SLOT_AMOUNT, scale(v as f32, 10.0)));
                    entries.push((element_slot(elem), 1.0));
                    cost
                }
                Mov(v, cost) => {
                    entries.push((SLOT_AMOUNT, scale(v as f32, 10.0)));
                    entries.push((SLOT_MOVE_VALUE, scale(v as f32, 10.0)));
                    cost
                }
                Inf(v, cost) | Heal(v, cost) => {
                    entries.push((SLOT_AMOUNT, scale(v as f32, 10.0)));
                    cost
                }
                Zero(cost) => cost,
            };
            if has_cost {
                entries.push((SLOT_COST, scale(1.0, 10.0)));
            }
            assert_eq!(
                feat.scalars,
                golden_scalars(&entries),
                "CallToArmsAbilitySelect scalar mismatch for '{unit_id}' slot {slot_idx}"
            );
        }
    }
}

#[test]
fn golden_flight_destination_choice_encodes_relative_coords_and_cost() {
    let mut state = setup_base_state();
    state.players[0].position = Some(mk_types::hex::HexCoord::new(1, -1));
    state.players[0].pending.active = Some(make_choice(
        vec![CardEffect::Noop, CardEffect::Noop],
        ChoiceResolution::FlightDestination {
            options: vec![
                mk_types::pending::FlightOption {
                    coord: mk_types::hex::HexCoord::new(2, -1),
                    move_cost: 0,
                },
                mk_types::pending::FlightOption {
                    coord: mk_types::hex::HexCoord::new(3, -1),
                    move_cost: 2,
                },
            ],
        },
    ));
    let encoded = encode_actions(
        &state,
        0,
        &[
            LegalAction::ResolveChoice { choice_index: 0 },
            LegalAction::ResolveChoice { choice_index: 1 },
        ],
    );
    assert_eq!(
        encoded[0].scalars,
        golden_scalars(&[
            (SLOT_CHOICE_INDEX, 0.0),
            (SLOT_TARGET_DQ, scale(1.0, 10.0)),
            (SLOT_TARGET_DR, 0.0),
            (SLOT_COST, 0.0),
        ])
    );
    assert_eq!(
        encoded[1].scalars,
        golden_scalars(&[
            (SLOT_CHOICE_INDEX, scale(1.0, 5.0)),
            (SLOT_TARGET_DQ, scale(2.0, 10.0)),
            (SLOT_TARGET_DR, 0.0),
            (SLOT_COST, scale(2.0, 10.0)),
        ])
    );
}

#[test]
fn golden_control_over_offers_encodes_all_four_boolean_combinations() {
    let state = create_solo_game(42, Hero::Arythea);
    let actions = [
        LegalAction::ResolveControlOverOffers {
            remove_middle_aa: false,
            remove_middle_spell: false,
        },
        LegalAction::ResolveControlOverOffers {
            remove_middle_aa: true,
            remove_middle_spell: false,
        },
        LegalAction::ResolveControlOverOffers {
            remove_middle_aa: false,
            remove_middle_spell: true,
        },
        LegalAction::ResolveControlOverOffers {
            remove_middle_aa: true,
            remove_middle_spell: true,
        },
    ];
    let encoded = encode_actions(&state, 0, &actions);

    let expected: [(f32, f32, f32); 4] = [
        (1.0, 0.0, 0.0),
        (0.0, 0.5, 1.0 / 5.0),
        (0.0, 0.5, 2.0 / 5.0),
        (0.0, 1.0, 3.0 / 5.0),
    ];
    for (idx, (is_end, amount, choice_index)) in expected.into_iter().enumerate() {
        assert_eq!(
            encoded[idx].scalars,
            golden_scalars(&[
                (SLOT_IS_END, is_end),
                (SLOT_AMOUNT, amount),
                (SLOT_CHOICE_INDEX, choice_index),
            ]),
            "combination index {idx} mismatch"
        );
    }
}
