use mk_engine::action_pipeline::apply_legal_action;
use mk_engine::legal_actions::enumerate_legal_actions_with_undo;
use mk_engine::setup::create_solo_game;
use mk_engine::undo::UndoStack;
use mk_types::enums::{
    BasicManaColor, CombatPhase, Hero, ManaColor, ManaSourceType, RoundPhase, SiteType, TimeOfDay,
    UnitState,
};
use mk_types::hex::HexCoord;
use mk_types::ids::{
    CardId, ModifierId, RuinsTokenId, SourceDieId, UnitId, UnitInstanceId,
};
use mk_types::legal_action::{LegalAction, ManaSourceInfo};
use mk_types::modifier::{
    ActiveModifier, ModifierDuration, ModifierEffect, ModifierScope, ModifierSource, RuleOverride,
};
use mk_types::pending::{ActivePending, AltemMagesManaScaling, UnitAbilityChoiceOption};
use mk_types::state::{
    CombatState, GameState, ManaToken, ManaTokenSource, PlayerFlags, PlayerUnit, RuinsToken,
    Site, SourceDie, StoredManaDie,
};

const UNIT_FIRE_MAGES: &str = "fire_mages";
const UNIT_ALTEM_MAGES: &str = "altem_mages";
const UNIT_INSTANCE_FM: &str = "unit_fm";
const UNIT_INSTANCE_AM: &str = "unit_am";
const CARD_MARCH: &str = "march";
const CARD_RAGE: &str = "rage";
const CARD_FIREBALL: &str = "fireball";
const CARD_SPARE_SPELL: &str = "snowstorm";
const ALTAR_BLUE: &str = "altar_blue";
const ALTAR_ALL_COLORS: &str = "altar_all_colors";
const DIE_RED: &str = "test_red_die";
const DIE_BLUE: &str = "test_blue_die";
const DIE_BLUE_2: &str = "test_blue_die_2";
const DIE_GREEN: &str = "test_green_die";
const DIE_GOLD: &str = "test_gold_die";
const DIE_BLACK: &str = "test_black_die";
const MOD_OVERRIDE: &str = "test_rule_override";
const CARD_OVERRIDE_SOURCE: &str = "amulet_of_the_sun";

fn base_state(time_of_day: TimeOfDay) -> GameState {
    let mut state = create_solo_game(42, Hero::Arythea);
    state.round_phase = RoundPhase::PlayerTurns;
    state.time_of_day = time_of_day;
    state.players[0].hand = vec![CardId::from(CARD_MARCH)];
    state.players[0].pure_mana.clear();
    state.players[0].crystals = Default::default();
    state.players[0].units.clear();
    state.source.dice.clear();
    state
}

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

fn add_unit(state: &mut GameState, unit_id: &str, instance_id: &str) {
    let level = mk_data::units::get_unit(unit_id)
        .expect("known unit")
        .level;
    state.players[0].units.push(PlayerUnit {
        instance_id: UnitInstanceId::from(instance_id),
        unit_id: UnitId::from(unit_id),
        level,
        state: UnitState::Ready,
        wounded: false,
        poisoned: false,
        used_resistance_this_combat: false,
        used_ability_indices: Vec::new(),
        mana_token: None,
    });
}

fn add_rule_override(state: &mut GameState, id: &str, rule: RuleOverride) {
    let player_id = state.players[0].id.clone();
    state.active_modifiers.push(ActiveModifier {
        id: ModifierId::from(id),
        source: ModifierSource::Card {
            card_id: CardId::from(CARD_OVERRIDE_SOURCE),
            player_id: player_id.clone(),
        },
        duration: ModifierDuration::Turn,
        scope: ModifierScope::SelfScope,
        effect: ModifierEffect::RuleOverride { rule },
        created_at_round: state.round,
        created_by_player_id: player_id,
    });
}

fn place_site(state: &mut GameState, site_type: SiteType, city_color: Option<BasicManaColor>) {
    let coord = HexCoord::new(0, 0);
    state.players[0].position = Some(coord);
    let hex = state.map.hexes.get_mut(&coord.key()).expect("starting hex");
    hex.site = Some(Site {
        site_type,
        owner: Some(state.players[0].id.clone()),
        is_conquered: true,
        is_burned: false,
        city_color,
        mine_color: None,
        deep_mine_colors: None,
    });
}

fn place_altar(state: &mut GameState, token_id: &str) {
    let coord = HexCoord::new(0, 0);
    state.players[0].position = Some(coord);
    let hex = state.map.hexes.get_mut(&coord.key()).expect("starting hex");
    hex.site = Some(Site {
        site_type: SiteType::AncientRuins,
        owner: None,
        is_conquered: false,
        is_burned: false,
        city_color: None,
        mine_color: None,
        deep_mine_colors: None,
    });
    hex.ruins_token = Some(RuinsToken {
        token_id: RuinsTokenId::from(token_id),
        is_revealed: true,
    });
}

fn find_activate_unit(state: &GameState, instance_id: &str, ability_index: usize) -> Option<LegalAction> {
    let legal = enumerate_legal_actions_with_undo(state, 0, &UndoStack::new());
    legal
        .actions
        .into_iter()
        .find(|action| {
            matches!(
                action,
                LegalAction::ActivateUnit {
                    unit_instance_id,
                    ability_index: idx,
                } if unit_instance_id.as_str() == instance_id && *idx == ability_index
            )
        })
}

fn find_buy_spell(state: &GameState, spell_id: &str) -> Option<LegalAction> {
    let legal = enumerate_legal_actions_with_undo(state, 0, &UndoStack::new());
    legal
        .actions
        .into_iter()
        .find(|action| {
            matches!(
                action,
                LegalAction::BuySpell { card_id, .. } if card_id.as_str() == spell_id
            )
        })
}

fn find_altar_tribute(state: &GameState) -> Option<LegalAction> {
    let legal = enumerate_legal_actions_with_undo(state, 0, &UndoStack::new());
    legal
        .actions
        .into_iter()
        .find(|action| matches!(action, LegalAction::AltarTribute { .. }))
}

// =============================================================================
// Unit ability mana costs
// =============================================================================

#[test]
fn fire_mages_fire_attack_can_be_paid_with_red_source_die() {
    let mut state = base_state(TimeOfDay::Day);
    add_unit(&mut state, UNIT_FIRE_MAGES, UNIT_INSTANCE_FM);
    state.combat = Some(Box::new(CombatState {
        phase: CombatPhase::Attack,
        ..CombatState::default()
    }));
    state
        .source
        .dice
        .push(source_die(DIE_RED, ManaColor::Red, false));

    let mut undo = UndoStack::new();
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let action = legal
        .actions
        .iter()
        .find(|action| {
            matches!(
                action,
                LegalAction::ActivateUnit {
                    unit_instance_id,
                    ability_index: 1,
                } if unit_instance_id.as_str() == UNIT_INSTANCE_FM
            )
        })
        .cloned()
        .expect("Fire Mages Fire Attack (ability 1) should be offered with an unused red Source die");

    apply_legal_action(&mut state, &mut undo, 0, &action, legal.epoch).unwrap();

    assert_eq!(state.players[0].combat_accumulator.attack.normal, 6);
    assert_eq!(
        state.players[0].combat_accumulator.attack.normal_elements.fire,
        6
    );
    assert_eq!(state.players[0].used_die_ids, vec![SourceDieId::from(DIE_RED)]);
    assert!(state.players[0]
        .flags
        .contains(PlayerFlags::USED_MANA_FROM_SOURCE));
    assert_eq!(
        state.source.dice[0].taken_by_player_id.as_ref(),
        Some(&state.players[0].id)
    );
}

#[test]
fn fire_mages_gold_payment_respects_day_night_dungeon_and_override() {
    // 1. Gold Source die during Day pays Fire Mages Fire Attack.
    let mut day = base_state(TimeOfDay::Day);
    add_unit(&mut day, UNIT_FIRE_MAGES, UNIT_INSTANCE_FM);
    day.combat = Some(Box::new(CombatState {
        phase: CombatPhase::Attack,
        ..CombatState::default()
    }));
    day.source
        .dice
        .push(source_die(DIE_GOLD, ManaColor::Gold, false));

    let action = find_activate_unit(&day, UNIT_INSTANCE_FM, 1)
        .expect("Gold Source die should pay Fire Mages during Day");
    let mut undo = UndoStack::new();
    let epoch = day.action_epoch;
    apply_legal_action(&mut day, &mut undo, 0, &action, epoch).unwrap();
    assert_eq!(day.players[0].combat_accumulator.attack.normal, 6);
    assert_eq!(day.players[0].used_die_ids, vec![SourceDieId::from(DIE_GOLD)]);

    // 2. Under night_mana_rules during Day (Dungeon/Tomb rules), Gold die and Gold token are blocked.
    let mut dungeon = base_state(TimeOfDay::Day);
    add_unit(&mut dungeon, UNIT_FIRE_MAGES, UNIT_INSTANCE_FM);
    dungeon.combat = Some(Box::new(CombatState {
        phase: CombatPhase::Attack,
        night_mana_rules: true,
        units_allowed: true,
        ..CombatState::default()
    }));
    dungeon
        .source
        .dice
        .push(source_die(DIE_GOLD, ManaColor::Gold, false));
    dungeon.players[0].pure_mana.push(mana_token(ManaColor::Gold));
    assert!(
        find_activate_unit(&dungeon, UNIT_INSTANCE_FM, 1).is_none(),
        "Gold die and Gold token must be rejected under night_mana_rules without AllowGoldAtNight"
    );

    // 3. At Night, depleted Gold die and Gold token are blocked without AllowGoldAtNight.
    let mut night = base_state(TimeOfDay::Night);
    add_unit(&mut night, UNIT_FIRE_MAGES, UNIT_INSTANCE_FM);
    night.combat = Some(Box::new(CombatState {
        phase: CombatPhase::Attack,
        ..CombatState::default()
    }));
    night
        .source
        .dice
        .push(source_die(DIE_GOLD, ManaColor::Gold, true));
    assert!(find_activate_unit(&night, UNIT_INSTANCE_FM, 1).is_none());

    let mut night_token = night.clone();
    night_token.source.dice.clear();
    night_token
        .players[0]
        .pure_mana
        .push(mana_token(ManaColor::Gold));
    assert!(
        find_activate_unit(&night_token, UNIT_INSTANCE_FM, 1).is_none(),
        "Gold token must be rejected at Night without AllowGoldAtNight"
    );

    // 4. AllowGoldAtNight unlocks both depleted Gold die and Gold token at Night.
    add_rule_override(&mut night, MOD_OVERRIDE, RuleOverride::AllowGoldAtNight);
    let action = find_activate_unit(&night, UNIT_INSTANCE_FM, 1)
        .expect("AllowGoldAtNight should unlock depleted Gold Source die at Night");
    let epoch = night.action_epoch;
    apply_legal_action(&mut night, &mut UndoStack::new(), 0, &action, epoch).unwrap();
    assert_eq!(night.players[0].used_die_ids, vec![SourceDieId::from(DIE_GOLD)]);
}

#[test]
fn unit_mana_payment_supports_extra_source_die_mana_steal_and_source_blocked() {
    // Reserved Mana Steal die works even after the free shared Source die is used.
    let mut state = base_state(TimeOfDay::Day);
    add_unit(&mut state, UNIT_FIRE_MAGES, UNIT_INSTANCE_FM);
    state.combat = Some(Box::new(CombatState {
        phase: CombatPhase::Attack,
        ..CombatState::default()
    }));
    state
        .players[0]
        .flags
        .insert(PlayerFlags::USED_MANA_FROM_SOURCE);
    let mut stolen = source_die(DIE_RED, ManaColor::Red, false);
    stolen.taken_by_player_id = Some(state.players[0].id.clone());
    state.source.dice.push(stolen);
    state.players[0].tactic_state.stored_mana_die = Some(StoredManaDie {
        die_id: SourceDieId::from(DIE_RED),
        color: ManaColor::Red,
    });

    let action = find_activate_unit(&state, UNIT_INSTANCE_FM, 1)
        .expect("Reserved Mana Steal die should pay unit mana cost when shared die is spent");
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut UndoStack::new(), 0, &action, epoch).unwrap();
    assert!(state.players[0].tactic_state.mana_steal_used_this_turn);
    assert!(state.players[0].used_die_ids.is_empty());

    // SourceBlocked prevents using shared Source dice (even if unused).
    let mut blocked = base_state(TimeOfDay::Day);
    add_unit(&mut blocked, UNIT_FIRE_MAGES, UNIT_INSTANCE_FM);
    blocked.combat = Some(Box::new(CombatState {
        phase: CombatPhase::Attack,
        ..CombatState::default()
    }));
    blocked
        .source
        .dice
        .push(source_die(DIE_RED, ManaColor::Red, false));
    add_rule_override(&mut blocked, MOD_OVERRIDE, RuleOverride::SourceBlocked);
    assert!(
        find_activate_unit(&blocked, UNIT_INSTANCE_FM, 1).is_none(),
        "SourceBlocked must block shared Source dice for unit abilities"
    );
}

#[test]
fn unit_mana_payment_priority_spends_source_die_before_crystal() {
    let mut state = base_state(TimeOfDay::Day);
    add_unit(&mut state, UNIT_FIRE_MAGES, UNIT_INSTANCE_FM);
    state.combat = Some(Box::new(CombatState {
        phase: CombatPhase::Attack,
        ..CombatState::default()
    }));
    state.players[0].crystals.red = 1;
    state
        .source
        .dice
        .push(source_die(DIE_RED, ManaColor::Red, false));

    let action = find_activate_unit(&state, UNIT_INSTANCE_FM, 1).unwrap();
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut UndoStack::new(), 0, &action, epoch).unwrap();

    assert_eq!(
        state.players[0].crystals.red, 1,
        "Permanent crystal should be preserved when a free Source die is available"
    );
    assert_eq!(state.players[0].used_die_ids, vec![SourceDieId::from(DIE_RED)]);
}

// =============================================================================
// Altem Mages (black modifier + ColdFire scaling)
// =============================================================================

#[test]
fn altem_mages_black_bonus_paid_with_black_die_at_night_and_blocked_by_day() {
    // 1. Night + Black Source die -> offered and spends Black die.
    let mut night = base_state(TimeOfDay::Night);
    add_unit(&mut night, UNIT_ALTEM_MAGES, UNIT_INSTANCE_AM);
    night.combat = Some(Box::new(CombatState {
        phase: CombatPhase::Attack,
        ..CombatState::default()
    }));
    night
        .source
        .dice
        .push(source_die(DIE_BLACK, ManaColor::Black, false));

    let action = find_activate_unit(&night, UNIT_INSTANCE_AM, 2)
        .expect("Altem Mages black modifier should be offered with a Black Source die at Night");
    let epoch = night.action_epoch;
    apply_legal_action(&mut night, &mut UndoStack::new(), 0, &action, epoch).unwrap();

    assert_eq!(
        night.players[0].used_die_ids,
        vec![SourceDieId::from(DIE_BLACK)]
    );
    assert!(matches!(
        night.players[0].pending.active,
        Some(ActivePending::UnitAbilityChoice { ref options, .. })
            if options.len() == 2
                && options.contains(&UnitAbilityChoiceOption::TransformAttacksToColdFire)
                && options.contains(&UnitAbilityChoiceOption::AddSiegeToAllAttacks)
    ));

    // 2. Day + depleted Black die or Black token -> NOT offered without AllowBlackAtDay.
    let mut day = base_state(TimeOfDay::Day);
    add_unit(&mut day, UNIT_ALTEM_MAGES, UNIT_INSTANCE_AM);
    day.combat = Some(Box::new(CombatState {
        phase: CombatPhase::Attack,
        ..CombatState::default()
    }));
    day.source
        .dice
        .push(source_die(DIE_BLACK, ManaColor::Black, true));
    assert!(find_activate_unit(&day, UNIT_INSTANCE_AM, 2).is_none());

    let mut day_token = day.clone();
    day_token.source.dice.clear();
    day_token
        .players[0]
        .pure_mana
        .push(mana_token(ManaColor::Black));
    assert!(
        find_activate_unit(&day_token, UNIT_INSTANCE_AM, 2).is_none(),
        "Black token must not pay Altem Mages during Day without AllowBlackAtDay"
    );

    // 3. Day + depleted Black die + AllowBlackAtDay -> offered and spends Black die.
    add_rule_override(&mut day, MOD_OVERRIDE, RuleOverride::AllowBlackAtDay);
    let action = find_activate_unit(&day, UNIT_INSTANCE_AM, 2)
        .expect("AllowBlackAtDay should unlock depleted Black die for Altem Mages");
    let epoch = day.action_epoch;
    apply_legal_action(&mut day, &mut UndoStack::new(), 0, &action, epoch).unwrap();
    assert_eq!(day.players[0].used_die_ids, vec![SourceDieId::from(DIE_BLACK)]);
}

#[test]
fn altem_mages_coldfire_scaling_accepts_source_dice_and_enforces_die_limit() {
    // 1. Blue die + Red die with 1 shared free die -> Free, Blue, Red offered, NOT Both.
    let mut one_die_budget = base_state(TimeOfDay::Day);
    add_unit(&mut one_die_budget, UNIT_ALTEM_MAGES, UNIT_INSTANCE_AM);
    one_die_budget.combat = Some(Box::new(CombatState {
        phase: CombatPhase::Attack,
        ..CombatState::default()
    }));
    one_die_budget.source.dice = vec![
        source_die(DIE_BLUE, ManaColor::Blue, false),
        source_die(DIE_RED, ManaColor::Red, false),
    ];

    let activate = find_activate_unit(&one_die_budget, UNIT_INSTANCE_AM, 1).unwrap();
    let epoch = one_die_budget.action_epoch;
    let mut undo = UndoStack::new();
    apply_legal_action(&mut one_die_budget, &mut undo, 0, &activate, epoch).unwrap();

    let Some(ActivePending::UnitAbilityChoice { ref options, .. }) =
        one_die_budget.players[0].pending.active
    else {
        panic!("expected Altem Mages ColdFire UnitAbilityChoice");
    };
    let expected_options = vec![
        UnitAbilityChoiceOption::GainColdFireAttack {
            value: 5,
            mana_cost: AltemMagesManaScaling::Free,
        },
        UnitAbilityChoiceOption::GainColdFireBlock {
            value: 5,
            mana_cost: AltemMagesManaScaling::Free,
        },
        UnitAbilityChoiceOption::GainColdFireAttack {
            value: 7,
            mana_cost: AltemMagesManaScaling::Blue,
        },
        UnitAbilityChoiceOption::GainColdFireBlock {
            value: 7,
            mana_cost: AltemMagesManaScaling::Blue,
        },
        UnitAbilityChoiceOption::GainColdFireAttack {
            value: 7,
            mana_cost: AltemMagesManaScaling::Red,
        },
        UnitAbilityChoiceOption::GainColdFireBlock {
            value: 7,
            mana_cost: AltemMagesManaScaling::Red,
        },
    ];
    assert_eq!(
        *options, expected_options,
        "1 free die must allow exact Free, Blue, and Red Attack/Block choices (no Both Attack or Both Block)"
    );

    // Resolving Blue Attack 7 consumes the Blue Source die.
    let blue_atk_idx = options
        .iter()
        .position(|opt| {
            matches!(
                opt,
                UnitAbilityChoiceOption::GainColdFireAttack {
                    value: 7,
                    mana_cost: AltemMagesManaScaling::Blue,
                }
            )
        })
        .unwrap();
    let epoch = one_die_budget.action_epoch;
    apply_legal_action(
        &mut one_die_budget,
        &mut undo,
        0,
        &LegalAction::ResolveChoice {
            choice_index: blue_atk_idx,
        },
        epoch,
    )
    .unwrap();
    assert_eq!(one_die_budget.players[0].combat_accumulator.attack.normal, 7);
    assert_eq!(
        one_die_budget.players[0].used_die_ids,
        vec![SourceDieId::from(DIE_BLUE)]
    );

    // 2. With ExtraSourceDie, Blue die + Red die unlocks Both (9) and spends both dice.
    let mut two_die_budget = base_state(TimeOfDay::Day);
    add_unit(&mut two_die_budget, UNIT_ALTEM_MAGES, UNIT_INSTANCE_AM);
    two_die_budget.combat = Some(Box::new(CombatState {
        phase: CombatPhase::Attack,
        ..CombatState::default()
    }));
    two_die_budget.source.dice = vec![
        source_die(DIE_BLUE, ManaColor::Blue, false),
        source_die(DIE_RED, ManaColor::Red, false),
    ];
    add_rule_override(&mut two_die_budget, MOD_OVERRIDE, RuleOverride::ExtraSourceDie);

    let activate = find_activate_unit(&two_die_budget, UNIT_INSTANCE_AM, 1).unwrap();
    let epoch = two_die_budget.action_epoch;
    let mut undo = UndoStack::new();
    apply_legal_action(&mut two_die_budget, &mut undo, 0, &activate, epoch).unwrap();
    let both_idx = match &two_die_budget.players[0].pending.active {
        Some(ActivePending::UnitAbilityChoice { options, .. }) => options
            .iter()
            .position(|opt| {
                matches!(
                    opt,
                    UnitAbilityChoiceOption::GainColdFireAttack {
                        value: 9,
                        mana_cost: AltemMagesManaScaling::Both,
                    }
                )
            })
            .expect("ExtraSourceDie should unlock Both option"),
        other => panic!("unexpected pending: {:?}", other),
    };
    let epoch = two_die_budget.action_epoch;
    apply_legal_action(
        &mut two_die_budget,
        &mut undo,
        0,
        &LegalAction::ResolveChoice {
            choice_index: both_idx,
        },
        epoch,
    )
    .unwrap();
    assert_eq!(two_die_budget.players[0].combat_accumulator.attack.normal, 9);
    assert_eq!(
        two_die_budget.players[0].used_die_ids,
        vec![SourceDieId::from(DIE_BLUE), SourceDieId::from(DIE_RED)]
    );

    // 3. Joint backtracking: 1 Blue crystal + 1 Gold die (Day) unlocks Both (9)
    //    and spends Blue crystal + Gold die rather than greedily consuming Gold for Blue.
    let mut joint = base_state(TimeOfDay::Day);
    add_unit(&mut joint, UNIT_ALTEM_MAGES, UNIT_INSTANCE_AM);
    joint.combat = Some(Box::new(CombatState {
        phase: CombatPhase::Attack,
        ..CombatState::default()
    }));
    joint.players[0].crystals.blue = 1;
    joint
        .source
        .dice
        .push(source_die(DIE_GOLD, ManaColor::Gold, false));

    let activate = find_activate_unit(&joint, UNIT_INSTANCE_AM, 1).unwrap();
    let epoch = joint.action_epoch;
    let mut undo = UndoStack::new();
    apply_legal_action(&mut joint, &mut undo, 0, &activate, epoch).unwrap();
    let both_idx = match &joint.players[0].pending.active {
        Some(ActivePending::UnitAbilityChoice { options, .. }) => options
            .iter()
            .position(|opt| {
                matches!(
                    opt,
                    UnitAbilityChoiceOption::GainColdFireAttack {
                        value: 9,
                        mana_cost: AltemMagesManaScaling::Both,
                    }
                )
            })
            .expect("Blue crystal + Gold die should unlock Both option"),
        other => panic!("unexpected pending: {:?}", other),
    };
    let epoch = joint.action_epoch;
    apply_legal_action(
        &mut joint,
        &mut undo,
        0,
        &LegalAction::ResolveChoice {
            choice_index: both_idx,
        },
        epoch,
    )
    .unwrap();
    assert_eq!(joint.players[0].combat_accumulator.attack.normal, 9);
    assert_eq!(joint.players[0].crystals.blue, 0);
    assert_eq!(joint.players[0].spent_crystals_this_turn.blue, 1);
    assert_eq!(joint.players[0].used_die_ids, vec![SourceDieId::from(DIE_GOLD)]);
}

// =============================================================================
// BuySpell
// =============================================================================

#[test]
fn buy_spell_can_be_paid_with_matching_or_gold_source_die_and_blocks_gold_at_night() {
    // 1. Conquered Mage Tower + Red Source die pays for Fireball.
    let mut state = base_state(TimeOfDay::Day);
    place_site(&mut state, SiteType::MageTower, None);
    state.players[0].flags.insert(PlayerFlags::IS_INTERACTING);
    state.players[0].influence_points = 7;
    state.offers.spells = vec![CardId::from(CARD_FIREBALL)];
    state.decks.spell_deck = vec![CardId::from(CARD_SPARE_SPELL)];
    state
        .source
        .dice
        .push(source_die(DIE_RED, ManaColor::Red, false));

    let buy = find_buy_spell(&state, CARD_FIREBALL)
        .expect("BuySpell should be offered with matching Red Source die");
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut UndoStack::new(), 0, &buy, epoch).unwrap();
    assert_eq!(state.players[0].deck[0].as_str(), CARD_FIREBALL);
    assert_eq!(state.players[0].used_die_ids, vec![SourceDieId::from(DIE_RED)]);
    assert!(state.players[0]
        .flags
        .contains(PlayerFlags::USED_MANA_FROM_SOURCE));

    // 2. Conquered Blue City + Gold Source die during Day pays for Fireball.
    let mut blue_city = base_state(TimeOfDay::Day);
    place_site(&mut blue_city, SiteType::City, Some(BasicManaColor::Blue));
    blue_city
        .players[0]
        .flags
        .insert(PlayerFlags::IS_INTERACTING);
    blue_city.players[0].influence_points = 7;
    blue_city.offers.spells = vec![CardId::from(CARD_FIREBALL)];
    blue_city
        .source
        .dice
        .push(source_die(DIE_GOLD, ManaColor::Gold, false));

    let buy = find_buy_spell(&blue_city, CARD_FIREBALL)
        .expect("BuySpell should be offered with Gold Source die during Day");
    let epoch = blue_city.action_epoch;
    apply_legal_action(&mut blue_city, &mut UndoStack::new(), 0, &buy, epoch).unwrap();
    assert_eq!(
        blue_city.players[0].used_die_ids,
        vec![SourceDieId::from(DIE_GOLD)]
    );

    // 3. Night + Gold die or Gold token -> blocked unless AllowGoldAtNight.
    let mut night = base_state(TimeOfDay::Night);
    place_site(&mut night, SiteType::MageTower, None);
    night.players[0].flags.insert(PlayerFlags::IS_INTERACTING);
    night.players[0].influence_points = 7;
    night.offers.spells = vec![CardId::from(CARD_FIREBALL)];
    night
        .source
        .dice
        .push(source_die(DIE_GOLD, ManaColor::Gold, true));
    night.players[0].pure_mana.push(mana_token(ManaColor::Gold));
    assert!(
        find_buy_spell(&night, CARD_FIREBALL).is_none(),
        "Gold die and Gold token must not pay BuySpell at Night without AllowGoldAtNight"
    );

    add_rule_override(&mut night, MOD_OVERRIDE, RuleOverride::AllowGoldAtNight);
    assert!(
        find_buy_spell(&night, CARD_FIREBALL).is_some(),
        "AllowGoldAtNight should allow Gold mana for BuySpell at Night"
    );
}

// =============================================================================
// Altar tribute
// =============================================================================

#[test]
fn altar_tribute_accepts_source_dice_and_enforces_die_limit_and_night_gold_rules() {
    // 1. 2 Blue crystals + 1 Blue Source die pays altar_blue (3 Blue).
    let mut state = base_state(TimeOfDay::Day);
    place_altar(&mut state, ALTAR_BLUE);
    state.players[0].crystals.blue = 2;
    state
        .source
        .dice
        .push(source_die(DIE_BLUE, ManaColor::Blue, false));

    let tribute = find_altar_tribute(&state)
        .expect("AltarTribute should be offered with 2 Blue crystals + 1 Blue Source die");
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut UndoStack::new(), 0, &tribute, epoch).unwrap();

    assert_eq!(state.players[0].fame, 7);
    assert_eq!(state.players[0].crystals.blue, 0);
    assert_eq!(
        state.players[0].used_die_ids,
        vec![SourceDieId::from(DIE_BLUE)]
    );
    assert!(state.players[0]
        .flags
        .contains(PlayerFlags::USED_MANA_FROM_SOURCE));

    // 2. 1 Blue crystal + 2 Blue Source dice cannot pay altar_blue with only 1 free die.
    let mut capped = base_state(TimeOfDay::Day);
    place_altar(&mut capped, ALTAR_BLUE);
    capped.players[0].crystals.blue = 1;
    capped.source.dice = vec![
        source_die(DIE_BLUE, ManaColor::Blue, false),
        source_die(DIE_BLUE_2, ManaColor::Blue, false),
    ];
    assert!(
        find_altar_tribute(&capped).is_none(),
        "1 free Source die budget must not allow spending 2 shared dice on an Altar"
    );

    // Adding ExtraSourceDie unlocks spending both shared dice + 1 crystal.
    add_rule_override(&mut capped, MOD_OVERRIDE, RuleOverride::ExtraSourceDie);
    let tribute = find_altar_tribute(&capped)
        .expect("ExtraSourceDie should allow spending 2 shared dice + 1 crystal on altar_blue");
    let epoch = capped.action_epoch;
    apply_legal_action(&mut capped, &mut UndoStack::new(), 0, &tribute, epoch).unwrap();
    assert_eq!(capped.players[0].crystals.blue, 0);
    assert_eq!(
        capped.players[0].used_die_ids,
        vec![SourceDieId::from(DIE_BLUE), SourceDieId::from(DIE_BLUE_2)]
    );

    // 3. Joint backtracking on altar_all_colors: Blue/Green/White crystals + Gold die (Day).
    let mut all_colors = base_state(TimeOfDay::Day);
    place_altar(&mut all_colors, ALTAR_ALL_COLORS);
    all_colors.players[0].crystals.blue = 1;
    all_colors.players[0].crystals.green = 1;
    all_colors.players[0].crystals.white = 1;
    all_colors
        .source
        .dice
        .push(source_die(DIE_GOLD, ManaColor::Gold, false));

    let tribute = find_altar_tribute(&all_colors)
        .expect("Gold Source die should cover missing Red on all-colors altar during Day");
    let epoch = all_colors.action_epoch;
    apply_legal_action(&mut all_colors, &mut UndoStack::new(), 0, &tribute, epoch).unwrap();
    assert_eq!(all_colors.players[0].fame, 10);
    assert_eq!(all_colors.players[0].crystals.blue, 0);
    assert_eq!(all_colors.players[0].crystals.green, 0);
    assert_eq!(all_colors.players[0].crystals.white, 0);
    assert_eq!(
        all_colors.players[0].used_die_ids,
        vec![SourceDieId::from(DIE_GOLD)]
    );

    // 4. Night blocks Gold die and Gold token for AltarTribute, and direct invalid apply
    //    preserves state and undo stack.
    let mut night_altar = base_state(TimeOfDay::Night);
    place_altar(&mut night_altar, ALTAR_BLUE);
    night_altar.players[0].crystals.blue = 2;
    night_altar
        .source
        .dice
        .push(source_die(DIE_GOLD, ManaColor::Gold, true));
    night_altar
        .players[0]
        .pure_mana
        .push(mana_token(ManaColor::Gold));
    assert!(find_altar_tribute(&night_altar).is_none());

    let mut undo = UndoStack::new();
    let mut prior_snapshot = night_altar.clone();
    prior_snapshot.players[0].move_points = 3;
    undo.save(&prior_snapshot);
    let epoch = night_altar.action_epoch;
    let invalid = LegalAction::AltarTribute {
        mana_sources: vec![
            ManaSourceInfo {
                source_type: ManaSourceType::Crystal,
                color: ManaColor::Blue,
                die_id: None,
            },
            ManaSourceInfo {
                source_type: ManaSourceType::Crystal,
                color: ManaColor::Blue,
                die_id: None,
            },
            ManaSourceInfo {
                source_type: ManaSourceType::Token,
                color: ManaColor::Gold,
                die_id: None,
            },
        ],
    };
    let err = apply_legal_action(&mut night_altar, &mut undo, 0, &invalid, epoch)
        .expect_err("Gold token must be rejected for AltarTribute at Night");
    assert!(
        format!("{err:?}").contains("Gold mana cannot be used under current night mana rules"),
        "expected night gold rejection error, got: {err:?}"
    );
    assert_eq!(night_altar.players[0].crystals.blue, 2);
    assert_eq!(night_altar.players[0].fame, 0);
    assert_eq!(night_altar.players[0].pure_mana.len(), 1);
    assert_eq!(night_altar.players[0].pure_mana[0].color, ManaColor::Gold);
    let restored = undo
        .undo()
        .expect("Rejected AltarTribute must preserve the original undo snapshot");
    assert_eq!(
        restored.players[0].move_points, 3,
        "Popped snapshot must be the original prior snapshot, not a newly saved one"
    );
    assert!(
        !undo.can_undo(),
        "Rejected AltarTribute must not push an extra snapshot onto the undo stack"
    );
}

// =============================================================================
// Shared free-die limit across card powering, units, BuySpell, and Altars
// =============================================================================

#[test]
fn free_die_limit_is_shared_between_card_powering_and_unit_buy_spell_altar() {
    // 1. Using the free Source die to power March blocks Fire Mages from using a 2nd Source die.
    let mut card_then_unit = base_state(TimeOfDay::Day);
    card_then_unit.players[0].hand = vec![CardId::from(CARD_RAGE)];
    add_unit(&mut card_then_unit, UNIT_FIRE_MAGES, UNIT_INSTANCE_FM);
    card_then_unit.combat = Some(Box::new(CombatState {
        phase: CombatPhase::Attack,
        ..CombatState::default()
    }));
    card_then_unit.source.dice = vec![
        source_die(DIE_RED, ManaColor::Red, false),
        source_die(DIE_GOLD, ManaColor::Gold, false),
    ];

    let mut undo = UndoStack::new();
    // Activate Fire Mages first using Red Source die -> consumes the free die.
    let activate = find_activate_unit(&card_then_unit, UNIT_INSTANCE_FM, 1).unwrap();
    let epoch = card_then_unit.action_epoch;
    apply_legal_action(&mut card_then_unit, &mut undo, 0, &activate, epoch).unwrap();
    assert_eq!(
        card_then_unit.players[0].used_die_ids,
        vec![SourceDieId::from(DIE_RED)]
    );

    // Powered Rage can no longer use the remaining Gold Source die.
    let legal = enumerate_legal_actions_with_undo(&card_then_unit, 0, &undo);
    assert!(
        !legal.actions.iter().any(|action| matches!(
            action,
            LegalAction::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_RAGE
        )),
        "Spending the free Source die on a unit ability must consume the shared turn die limit"
    );

    // 2. Powering March with Green Source die blocks BuySpell from using Red Source die.
    let mut card_then_spell = base_state(TimeOfDay::Day);
    place_site(&mut card_then_spell, SiteType::MageTower, None);
    card_then_spell.players[0].influence_points = 7;
    card_then_spell.offers.spells = vec![CardId::from(CARD_FIREBALL)];
    card_then_spell.source.dice = vec![
        source_die(DIE_GREEN, ManaColor::Green, false),
        source_die(DIE_RED, ManaColor::Red, false),
    ];

    let mut undo = UndoStack::new();
    let legal = enumerate_legal_actions_with_undo(&card_then_spell, 0, &undo);
    let powered_march = legal
        .actions
        .iter()
        .find(|action| {
            matches!(
                action,
                LegalAction::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_MARCH
            )
        })
        .cloned()
        .expect("Powered March should be offered with Green Source die");
    apply_legal_action(&mut card_then_spell, &mut undo, 0, &powered_march, legal.epoch).unwrap();

    card_then_spell
        .players[0]
        .flags
        .insert(PlayerFlags::IS_INTERACTING);
    assert!(
        find_buy_spell(&card_then_spell, CARD_FIREBALL).is_none(),
        "Powering a card with the free Source die must block BuySpell from taking a second die"
    );

    // 3. Powering March with Green Source die blocks AltarTribute from using Blue Source die.
    let mut card_then_altar = base_state(TimeOfDay::Day);
    place_altar(&mut card_then_altar, ALTAR_BLUE);
    card_then_altar.players[0].crystals.blue = 2;
    card_then_altar.source.dice = vec![
        source_die(DIE_GREEN, ManaColor::Green, false),
        source_die(DIE_BLUE, ManaColor::Blue, false),
    ];
    let mut undo = UndoStack::new();
    let legal = enumerate_legal_actions_with_undo(&card_then_altar, 0, &undo);
    let powered_march = legal
        .actions
        .iter()
        .find(|action| {
            matches!(
                action,
                LegalAction::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_MARCH
            )
        })
        .cloned()
        .unwrap();
    apply_legal_action(&mut card_then_altar, &mut undo, 0, &powered_march, legal.epoch).unwrap();
    assert!(
        find_altar_tribute(&card_then_altar).is_none(),
        "Powering a card with the free Source die must block AltarTribute from taking a second die"
    );
}
