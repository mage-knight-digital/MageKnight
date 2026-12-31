//! End-to-end tests for `RuleOverride::BlackAsAnyColor` and
//! `RuleOverride::GoldAsAnyColor` on Source dice (issue #1758).

use mk_data::cards::{
    CARD_ARYTHEA_MANA_PULL, CARD_BLOOD_OF_ANCIENTS, CARD_CRYSTALLIZE, CARD_FIREBALL,
    CARD_MANA_STORM, CARD_MARCH, CARD_PURE_MAGIC, CARD_WOUND,
};
use mk_data::skills::SKILL_KRANG_REGENERATE;
use mk_data::units::UNIT_FIRE_MAGES;
use mk_engine::action_pipeline::apply_legal_action;
use mk_engine::legal_actions::enumerate_legal_actions_with_undo;
use mk_engine::setup::create_solo_game;
use mk_engine::undo::UndoStack;
use mk_types::enums::{
    BasicManaColor, CombatPhase, Hero, ManaColor, ManaSourceType, RoundPhase, SiteType, TimeOfDay,
    UnitState,
};
use mk_types::hex::HexCoord;
use mk_types::ids::{CardId, ModifierId, SkillId, SourceDieId, UnitId, UnitInstanceId};
use mk_types::legal_action::{LegalAction, ManaSourceInfo};
use mk_types::modifier::{
    ActiveModifier, ModifierDuration, ModifierEffect, ModifierScope, ModifierSource, RuleOverride,
};
use mk_types::pending::RegenerateManaSource;
use mk_types::state::{
    CombatState, Crystals, GameState, LiberationSite, MagicalSeal, ManaToken, ManaTokenSource,
    PlayerFlags, PlayerUnit, Site, SourceDie,
};

const DIE_BLACK: &str = "die_black";
const DIE_BLACK_2: &str = "die_black_2";
const DIE_GOLD: &str = "die_gold";
const DIE_RED: &str = "die_red";
const UNIT_INSTANCE_FM: &str = "unit_fm_1";
const MOD_BLACK_WILD: &str = "mod_black_wild";
const MOD_GOLD_WILD: &str = "mod_gold_wild";
const MOD_ENDLESS_BLACK: &str = "mod_endless_black";

fn make_die(id: &str, color: ManaColor, is_depleted: bool) -> SourceDie {
    SourceDie {
        id: SourceDieId::from(id),
        color,
        is_depleted,
        taken_by_player_id: None,
    }
}

fn push_rule_override(state: &mut GameState, id: &str, rule: RuleOverride) {
    let player_id = state.players[0].id.clone();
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

fn make_combat(night_mana_rules: bool) -> Box<CombatState> {
    Box::new(CombatState {
        phase: CombatPhase::Attack,
        night_mana_rules,
        ..CombatState::default()
    })
}

fn apply_action(state: &mut GameState, undo: &mut UndoStack, action: LegalAction) {
    let legal = enumerate_legal_actions_with_undo(state, 0, undo);
    assert!(
        legal.actions.contains(&action),
        "expected {action:?} in legal actions: {:?}",
        legal.actions
    );
    apply_legal_action(state, undo, 0, &action, legal.epoch).expect("legal action should succeed");
}

#[test]
fn mana_pull_basic_day_lets_depleted_black_die_power_basic_card_and_undo() {
    let mut state = create_solo_game(42, Hero::Arythea);
    state.round_phase = RoundPhase::PlayerTurns;
    state.time_of_day = TimeOfDay::Day;
    state.players[0].hand = vec![CardId::from(CARD_ARYTHEA_MANA_PULL), CardId::from(CARD_MARCH)];
    state.players[0].pure_mana.clear();
    state.players[0].crystals = Crystals::default();
    state.source.dice = vec![make_die(DIE_BLACK, ManaColor::Black, true)];

    let mut undo = UndoStack::new();
    let march_powered_before = LegalAction::PlayCardPowered {
        hand_index: 1,
        card_id: CardId::from(CARD_MARCH),
        mana_color: Some(BasicManaColor::Green),
    };
    assert!(!enumerate_legal_actions_with_undo(&state, 0, &undo)
        .actions
        .contains(&march_powered_before));

    apply_action(
        &mut state,
        &mut undo,
        LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_ARYTHEA_MANA_PULL),
        },
    );

    let march_powered_after = LegalAction::PlayCardPowered {
        hand_index: 0,
        card_id: CardId::from(CARD_MARCH),
        mana_color: Some(BasicManaColor::Green),
    };
    apply_action(&mut state, &mut undo, march_powered_after);
    assert_eq!(state.players[0].move_points, 4);
    assert_eq!(state.players[0].used_die_ids, vec![SourceDieId::from(DIE_BLACK)]);

    // Undo restores move points and returns the Black die to unused state.
    apply_action(&mut state, &mut undo, LegalAction::Undo);
    assert_eq!(state.players[0].move_points, 0);
    assert!(state.players[0].used_die_ids.is_empty());
    assert!(state.source.dice[0].taken_by_player_id.is_none());
}

#[test]
fn mana_pull_basic_night_powers_card_and_strong_spell_with_two_black_dice() {
    let mut state = create_solo_game(42, Hero::Arythea);
    state.round_phase = RoundPhase::PlayerTurns;
    state.time_of_day = TimeOfDay::Night;
    state.players[0].hand = vec![
        CardId::from(CARD_ARYTHEA_MANA_PULL),
        CardId::from(CARD_MARCH),
        CardId::from(CARD_FIREBALL),
    ];
    state.players[0].pure_mana.clear();
    state.players[0].crystals = Crystals::default();
    state.source.dice = vec![
        make_die(DIE_BLACK, ManaColor::Black, false),
        make_die(DIE_BLACK_2, ManaColor::Black, false),
    ];

    let mut undo = UndoStack::new();
    apply_action(
        &mut state,
        &mut undo,
        LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_ARYTHEA_MANA_PULL),
        },
    );

    // Outside combat: single Black die powers March (Green).
    let march_powered = LegalAction::PlayCardPowered {
        hand_index: 0,
        card_id: CardId::from(CARD_MARCH),
        mana_color: Some(BasicManaColor::Green),
    };
    apply_action(&mut state, &mut undo, march_powered);
    while state.players[0].pending.has_active() {
        apply_action(&mut state, &mut undo, LegalAction::ResolveChoice { choice_index: 0 });
    }
    assert_eq!(state.players[0].move_points, 4);
    assert_eq!(state.players[0].used_die_ids.len(), 1);
    apply_action(&mut state, &mut undo, LegalAction::Undo);
    while state.players[0].pending.has_active() {
        apply_action(&mut state, &mut undo, LegalAction::Undo);
    }

    // In combat at Night with [Black_1, Black_2], Fireball strong (Red + Black) is castable
    // using 1 Black die as Red (BlackAsAnyColor) and 1 Black die as Black (Night rules).
    state.combat = Some(make_combat(false));
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let fireball_powered = LegalAction::PlayCardPowered {
        hand_index: 1,
        card_id: CardId::from(CARD_FIREBALL),
        mana_color: Some(BasicManaColor::Red),
    };
    assert!(
        legal.actions.contains(&fireball_powered),
        "expected strong Fireball at Night with 2 Black dice + BlackAsAnyColor; got {:?}",
        legal.actions
    );
    apply_action(&mut state, &mut undo, fireball_powered);
    // Strong spell pauses on mana payment selection when multiple pairs exist; resolve it.
    while state.players[0].pending.has_active() {
        apply_action(&mut state, &mut undo, LegalAction::ResolveChoice { choice_index: 0 });
    }
    assert_eq!(state.players[0].used_die_ids.len(), 2);
}

#[test]
fn black_as_any_color_does_not_unlock_day_strong_spell_black_token_or_endless_black() {
    let mut state = create_solo_game(42, Hero::Arythea);
    state.round_phase = RoundPhase::PlayerTurns;
    state.time_of_day = TimeOfDay::Day;
    state.combat = Some(make_combat(false));
    state.players[0].hand = vec![CardId::from(CARD_ARYTHEA_MANA_PULL), CardId::from(CARD_FIREBALL)];
    state.players[0].pure_mana = vec![ManaToken {
        color: ManaColor::Black,
        source: ManaTokenSource::Effect,
        cannot_power_spells: false,
    }];
    state.players[0].crystals = Crystals {
        red: 1,
        ..Crystals::default()
    };
    state.source.dice = vec![make_die(DIE_BLACK, ManaColor::Black, true)];

    let mut undo = UndoStack::new();
    apply_action(
        &mut state,
        &mut undo,
        LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_ARYTHEA_MANA_PULL),
        },
    );

    // Day strong Fireball stays blocked even with BlackAsAnyColor + Black die + Black token + Red crystal.
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(
        !legal.actions.iter().any(|a| matches!(
            a,
            LegalAction::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_FIREBALL
        )),
        "BlackAsAnyColor must not unlock Black spell costs during Day: {:?}",
        legal.actions
    );

    // Night: Black token and EndlessMana(Black) still cannot power basic March (Green).
    let mut night = create_solo_game(42, Hero::Arythea);
    night.round_phase = RoundPhase::PlayerTurns;
    night.time_of_day = TimeOfDay::Night;
    night.players[0].hand = vec![CardId::from(CARD_MARCH)];
    night.players[0].pure_mana = vec![ManaToken {
        color: ManaColor::Black,
        source: ManaTokenSource::Effect,
        cannot_power_spells: false,
    }];
    night.players[0].crystals = Crystals::default();
    night.source.dice.clear();
    push_rule_override(&mut night, MOD_BLACK_WILD, RuleOverride::BlackAsAnyColor);
    let pid = night.players[0].id.clone();
    night.active_modifiers.push(ActiveModifier {
        id: ModifierId::from(MOD_ENDLESS_BLACK),
        source: ModifierSource::Card {
            card_id: CardId::from(CARD_MANA_STORM),
            player_id: pid.clone(),
        },
        duration: ModifierDuration::Turn,
        scope: ModifierScope::SelfScope,
        effect: ModifierEffect::EndlessMana {
            colors: vec![ManaColor::Black],
        },
        created_at_round: night.round,
        created_by_player_id: pid,
    });

    let night_legal = enumerate_legal_actions_with_undo(&night, 0, &UndoStack::new());
    assert!(
        !night_legal
            .actions
            .iter()
            .any(|a| matches!(a, LegalAction::PlayCardPowered { .. })),
        "Black token and EndlessMana(Black) must not pay basic Green under BlackAsAnyColor"
    );
}

#[test]
fn mana_storm_powered_night_allows_gold_and_black_dice_across_consumers() {
    let mut state = create_solo_game(42, Hero::Arythea);
    state.round_phase = RoundPhase::PlayerTurns;
    state.time_of_day = TimeOfDay::Night;
    state.players[0].influence_points = 10;
    state.players[0].crystals = Crystals::default();
    state.players[0].pure_mana.clear();
    state.source.dice = vec![
        make_die(DIE_GOLD, ManaColor::Gold, true),
        make_die(DIE_BLACK, ManaColor::Black, false),
    ];
    push_rule_override(&mut state, MOD_BLACK_WILD, RuleOverride::BlackAsAnyColor);
    push_rule_override(&mut state, MOD_GOLD_WILD, RuleOverride::GoldAsAnyColor);
    for idx in 0..3 {
        push_rule_override(
            &mut state,
            &format!("mod_extra_{idx}"),
            RuleOverride::ExtraSourceDie,
        );
    }

    // 1. ActivateUnit (Fire Mages Red ability) in combat using Gold/Black wild dice.
    let mut combat_state = state.clone();
    combat_state.combat = Some(make_combat(false));
    combat_state.players[0].units.push(PlayerUnit {
        instance_id: UnitInstanceId::from(UNIT_INSTANCE_FM),
        unit_id: UnitId::from(UNIT_FIRE_MAGES),
        level: 3,
        state: UnitState::Ready,
        wounded: false,
        poisoned: false,
        used_ability_indices: Vec::new(),
        used_resistance_this_combat: false,
        mana_token: None,
    });
    let mut combat_undo = UndoStack::new();
    apply_action(
        &mut combat_state,
        &mut combat_undo,
        LegalAction::ActivateUnit {
            unit_instance_id: UnitInstanceId::from(UNIT_INSTANCE_FM),
            ability_index: 1, // costed Fire Attack 6 (Red)
        },
    );
    assert_eq!(combat_state.players[0].used_die_ids, vec![SourceDieId::from(DIE_GOLD)]);

    // 2. BuySpell at a Mage Tower using wild Gold/Black dice.
    let mut shop_state = state.clone();
    let pos = shop_state.players[0].position.unwrap();
    if let Some(hex) = shop_state.map.hexes.get_mut(&pos.key()) {
        hex.site = Some(Site {
            site_type: SiteType::MageTower,
            owner: Some(shop_state.players[0].id.clone()),
            is_conquered: true,
            is_burned: false,
            city_color: None,
            mine_color: None,
            deep_mine_colors: None,
            is_secret: false,
        });
    }
    shop_state.players[0].flags.insert(PlayerFlags::IS_INTERACTING);
    shop_state.offers.spells = vec![CardId::from(CARD_FIREBALL)];
    let mut shop_undo = UndoStack::new();
    apply_action(
        &mut shop_state,
        &mut shop_undo,
        LegalAction::BuySpell {
            card_id: CardId::from(CARD_FIREBALL),
            offer_index: 0,
            mana_color: BasicManaColor::Red,
        },
    );
    assert_eq!(shop_state.players[0].used_die_ids, vec![SourceDieId::from(DIE_GOLD)]);

    // 3. PureMagic powered (Blue + basic mana) consumes both wild dice.
    let mut pm_state = state.clone();
    pm_state.players[0].hand = vec![CardId::from(CARD_PURE_MAGIC)];
    let mut pm_undo = UndoStack::new();
    apply_action(
        &mut pm_state,
        &mut pm_undo,
        LegalAction::PlayCardPowered {
            hand_index: 0,
            card_id: CardId::from(CARD_PURE_MAGIC),
            mana_color: Some(BasicManaColor::Blue),
        },
    );
    assert!(pm_state.players[0].pending.has_active());

    // 4. BloodOfAncients basic sees wild Gold/Black Source dice in mana_payment_options.
    let mut boa_state = state.clone();
    boa_state.players[0].hand = vec![CardId::from(CARD_BLOOD_OF_ANCIENTS)];
    boa_state.offers.advanced_actions = vec![CardId::from(CARD_MANA_STORM)]; // White AA
    let mut boa_undo = UndoStack::new();
    apply_action(
        &mut boa_state,
        &mut boa_undo,
        LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_BLOOD_OF_ANCIENTS),
        },
    );
    assert!(boa_state.players[0].pending.has_active());
}

#[test]
fn day_dungeon_gold_die_wild_works_while_gold_token_stays_blocked() {
    let mut state = create_solo_game(42, Hero::Arythea);
    state.round_phase = RoundPhase::PlayerTurns;
    state.time_of_day = TimeOfDay::Day;
    state.combat = Some(make_combat(true)); // Dungeon/Tomb night mana rules
    state.players[0].hand = vec![CardId::from(CARD_FIREBALL)];
    state.players[0].crystals = Crystals::default();
    state.players[0].pure_mana = vec![ManaToken {
        color: ManaColor::Gold,
        source: ManaTokenSource::Effect,
        cannot_power_spells: false,
    }];
    state.source.dice = vec![make_die(DIE_GOLD, ManaColor::Gold, false)];
    push_rule_override(&mut state, MOD_GOLD_WILD, RuleOverride::GoldAsAnyColor);

    let mut undo = UndoStack::new();
    apply_action(
        &mut state,
        &mut undo,
        LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_FIREBALL),
        },
    );
    assert_eq!(state.players[0].used_die_ids, vec![SourceDieId::from(DIE_GOLD)]);
    assert_eq!(state.players[0].pure_mana.len(), 1, "Gold token must remain unspent");
}

#[test]
fn regenerate_bonus_draw_for_wild_black_die_only_not_black_token() {
    // Day: Black Source die + BlackAsAnyColor -> usable AND draws bonus card (Red match).
    let mut day_state = create_solo_game(42, Hero::Krang);
    day_state.round_phase = RoundPhase::PlayerTurns;
    day_state.time_of_day = TimeOfDay::Day;
    day_state.players[0].skills.push(SkillId::from(SKILL_KRANG_REGENERATE));
    day_state.players[0].hand = vec![CardId::from(CARD_WOUND)];
    day_state.players[0].pure_mana.clear();
    day_state.players[0].crystals = Crystals::default();
    day_state.source.dice = vec![make_die(DIE_BLACK, ManaColor::Black, true)];
    push_rule_override(&mut day_state, MOD_BLACK_WILD, RuleOverride::BlackAsAnyColor);

    let mut undo = UndoStack::new();
    let deck_before = day_state.players[0].deck.len();
    apply_action(
        &mut day_state,
        &mut undo,
        LegalAction::UseSkill {
            skill_id: SkillId::from(SKILL_KRANG_REGENERATE),
        },
    );
    // Single source (Black Source die) auto-resolves; if a choice appears, select the Black die.
    if let Some(mk_types::pending::ActivePending::Choice(pc)) = day_state.players[0].pending.active.clone() {
        let mk_types::pending::ChoiceResolution::RegenerateMana { sources, .. } = pc.resolution else {
            panic!("expected RegenerateMana choice");
        };
        let idx = sources
            .iter()
            .position(|s| *s == RegenerateManaSource::SourceDie(ManaColor::Black))
            .expect("Black Source die must be offered in Regenerate");
        apply_action(&mut day_state, &mut undo, LegalAction::ResolveChoice { choice_index: idx });
    }
    assert!(day_state.players[0].hand.iter().all(|c| c.as_str() != CARD_WOUND), "Wound must be healed");
    assert_eq!(day_state.players[0].used_die_ids, vec![SourceDieId::from(DIE_BLACK)]);
    assert_eq!(
        day_state.players[0].deck.len(),
        deck_before - 1,
        "wild Black die must trigger Red bonus draw"
    );

    // Night: Black token + BlackAsAnyColor -> usable, NO Red bonus draw.
    let mut night_state = create_solo_game(42, Hero::Krang);
    night_state.round_phase = RoundPhase::PlayerTurns;
    night_state.time_of_day = TimeOfDay::Night;
    night_state.players[0].skills.push(SkillId::from(SKILL_KRANG_REGENERATE));
    night_state.players[0].hand = vec![CardId::from(CARD_WOUND)];
    night_state.players[0].pure_mana = vec![ManaToken {
        color: ManaColor::Black,
        source: ManaTokenSource::Effect,
        cannot_power_spells: false,
    }];
    night_state.players[0].crystals = Crystals::default();
    night_state.source.dice.clear();
    push_rule_override(&mut night_state, MOD_BLACK_WILD, RuleOverride::BlackAsAnyColor);

    let mut night_undo = UndoStack::new();
    let night_deck_before = night_state.players[0].deck.len();
    apply_action(
        &mut night_state,
        &mut night_undo,
        LegalAction::UseSkill {
            skill_id: SkillId::from(SKILL_KRANG_REGENERATE),
        },
    );
    if night_state.players[0].pending.has_active() {
        apply_action(&mut night_state, &mut night_undo, LegalAction::ResolveChoice { choice_index: 0 });
    }
    assert!(night_state.players[0].hand.is_empty(), "Wound must be healed");
    assert_eq!(
        night_state.players[0].deck.len(),
        night_deck_before,
        "Black token must NOT trigger Red bonus draw under BlackAsAnyColor"
    );
}

#[test]
fn seal_graveyard_accepts_gold_die_under_gold_as_any_color_even_with_friendly_mana() {
    let mut state = create_solo_game(42, Hero::Arythea);
    state.round_phase = RoundPhase::PlayerTurns;
    state.time_of_day = TimeOfDay::Day;
    state.scenario_config.friendly_mana = true;
    let gy_coord = HexCoord::new(0, 0);
    let gy_key = gy_coord.key();
    state.players[0].position = Some(gy_coord);
    state.players[0].pure_mana.clear();
    state.players[0].crystals = Crystals::default();
    if let Some(hex) = state.map.hexes.get_mut(&gy_key) {
        hex.site = Some(Site {
            site_type: SiteType::Graveyard,
            owner: None,
            is_conquered: true,
            is_burned: false,
            city_color: None,
            mine_color: None,
            deep_mine_colors: None,
            is_secret: false,
        });
    }
    state.map.liberation_sites.insert(
        gy_key.clone(),
        LiberationSite {
            coord: gy_coord,
            site_type: SiteType::Graveyard,
            is_liberated: true,
            liberated_by: None,
            pending_spawns: Vec::new(),
            reward: None,
            reputation_bonus: 0,
            shield_on_liberate: true,
            requires_sealing: true,
            sealed_by: None,
        },
    );
    state.source.dice = vec![
        make_die(DIE_RED, ManaColor::Red, false),
        make_die(DIE_GOLD, ManaColor::Gold, false),
    ];
    push_rule_override(&mut state, MOD_GOLD_WILD, RuleOverride::GoldAsAnyColor);

    let seal_action = LegalAction::SealGraveyard {
        mana_source: ManaSourceInfo {
            source_type: ManaSourceType::Die,
            color: ManaColor::Gold,
            die_id: Some(DIE_GOLD.to_owned()),
        },
    };
    let mut undo = UndoStack::new();
    apply_action(&mut state, &mut undo, seal_action);
    assert_eq!(
        state.map.liberation_sites[&gy_key].sealed_by.as_ref(),
        Some(&state.players[0].id)
    );
    assert_eq!(state.players[0].used_die_ids, vec![SourceDieId::from(DIE_GOLD)]);
}

#[test]
fn gold_magical_seal_emits_single_action_for_wild_black_or_gold_die() {
    // Day + BlackAsAnyColor + only Black Source die (+ Black token which must NOT unlock it).
    let mut day_state = create_solo_game(42, Hero::Arythea);
    day_state.round_phase = RoundPhase::PlayerTurns;
    day_state.time_of_day = TimeOfDay::Day;
    day_state.magical_seals = vec![MagicalSeal {
        row: 5,
        threshold: 10,
        color: ManaColor::Gold,
    }];
    day_state.players[0].pure_mana = vec![ManaToken {
        color: ManaColor::Black,
        source: ManaTokenSource::Effect,
        cannot_power_spells: false,
    }];
    day_state.players[0].crystals = Crystals::default();
    day_state.source.dice = vec![make_die(DIE_BLACK, ManaColor::Black, true)];
    push_rule_override(&mut day_state, MOD_BLACK_WILD, RuleOverride::BlackAsAnyColor);

    let mut day_undo = UndoStack::new();
    let day_seals: Vec<_> = enumerate_legal_actions_with_undo(&day_state, 0, &day_undo)
        .actions
        .into_iter()
        .filter(|a| matches!(a, LegalAction::RemoveMagicalSeal { .. }))
        .collect();
    assert_eq!(
        day_seals,
        vec![LegalAction::RemoveMagicalSeal {
            row: 5,
            mana_color: ManaColor::Black,
        }],
        "must emit exactly 1 RemoveMagicalSeal(Black) without 4 basic duplicates"
    );
    apply_action(&mut day_state, &mut day_undo, day_seals[0].clone());
    assert!(day_state.magical_seals.is_empty());
    assert_eq!(day_state.players[0].used_die_ids, vec![SourceDieId::from(DIE_BLACK)]);

    // Night + GoldAsAnyColor + only Gold Source die.
    let mut night_state = create_solo_game(42, Hero::Arythea);
    night_state.round_phase = RoundPhase::PlayerTurns;
    night_state.time_of_day = TimeOfDay::Night;
    night_state.magical_seals = vec![MagicalSeal {
        row: 5,
        threshold: 10,
        color: ManaColor::Gold,
    }];
    night_state.players[0].pure_mana.clear();
    night_state.players[0].crystals = Crystals::default();
    night_state.source.dice = vec![make_die(DIE_GOLD, ManaColor::Gold, true)];
    push_rule_override(&mut night_state, MOD_GOLD_WILD, RuleOverride::GoldAsAnyColor);

    let mut night_undo = UndoStack::new();
    let night_seals: Vec<_> = enumerate_legal_actions_with_undo(&night_state, 0, &night_undo)
        .actions
        .into_iter()
        .filter(|a| matches!(a, LegalAction::RemoveMagicalSeal { .. }))
        .collect();
    assert_eq!(
        night_seals,
        vec![LegalAction::RemoveMagicalSeal {
            row: 5,
            mana_color: ManaColor::Gold,
        }],
        "must emit exactly 1 RemoveMagicalSeal(Gold) without 4 basic duplicates"
    );
    apply_action(&mut night_state, &mut night_undo, night_seals[0].clone());
    assert!(night_state.magical_seals.is_empty());
    assert_eq!(night_state.players[0].used_die_ids, vec![SourceDieId::from(DIE_GOLD)]);

    // Black Magical Seal during Day remains blocked under BlackAsAnyColor.
    let mut black_seal = create_solo_game(42, Hero::Arythea);
    black_seal.round_phase = RoundPhase::PlayerTurns;
    black_seal.time_of_day = TimeOfDay::Day;
    black_seal.magical_seals = vec![MagicalSeal {
        row: 5,
        threshold: 10,
        color: ManaColor::Black,
    }];
    black_seal.players[0].pure_mana.clear();
    black_seal.players[0].crystals = Crystals::default();
    black_seal.source.dice = vec![make_die(DIE_BLACK, ManaColor::Black, true)];
    push_rule_override(&mut black_seal, MOD_BLACK_WILD, RuleOverride::BlackAsAnyColor);
    assert!(!enumerate_legal_actions_with_undo(&black_seal, 0, &UndoStack::new())
        .actions
        .iter()
        .any(|a| matches!(a, LegalAction::RemoveMagicalSeal { .. })));
}

#[test]
fn crystallize_prefers_wild_black_die_over_existing_matching_crystal() {
    let mut state = create_solo_game(42, Hero::Arythea);
    state.round_phase = RoundPhase::PlayerTurns;
    state.time_of_day = TimeOfDay::Day;
    state.players[0].hand = vec![CardId::from(CARD_CRYSTALLIZE)];
    state.players[0].pure_mana.clear();
    state.players[0].crystals = Crystals {
        red: 1,
        ..Crystals::default()
    };
    state.source.dice = vec![make_die(DIE_BLACK, ManaColor::Black, true)];
    push_rule_override(&mut state, MOD_BLACK_WILD, RuleOverride::BlackAsAnyColor);

    let mut undo = UndoStack::new();
    apply_action(
        &mut state,
        &mut undo,
        LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_CRYSTALLIZE),
        },
    );
    // Red must be offered (BlackSharedDie ranks ahead of MatchingCrystal).
    let active = state.players[0].pending.active.clone().expect("crystallize choice");
    let mk_types::pending::ActivePending::Choice(pc) = active else {
        panic!("expected choice");
    };
    assert_eq!(pc.options.len(), 4, "all 4 basic colors should be crystallizable");
    // Option 0 is Red.
    apply_action(&mut state, &mut undo, LegalAction::ResolveChoice { choice_index: 0 });
    assert_eq!(state.players[0].crystals.red, 2);
    assert_eq!(state.players[0].used_die_ids, vec![SourceDieId::from(DIE_BLACK)]);
}

#[test]
fn pure_magic_post_payment_check_prevents_double_spending_single_black_die() {
    let mut state = create_solo_game(42, Hero::Arythea);
    state.round_phase = RoundPhase::PlayerTurns;
    state.time_of_day = TimeOfDay::Day;
    state.players[0].hand = vec![CardId::from(CARD_PURE_MAGIC)];
    state.players[0].pure_mana.clear();
    state.players[0].crystals = Crystals::default();
    state.source.dice = vec![make_die(DIE_BLACK, ManaColor::Black, true)];
    push_rule_override(&mut state, MOD_BLACK_WILD, RuleOverride::BlackAsAnyColor);
    push_rule_override(&mut state, "mod_extra_1", RuleOverride::ExtraSourceDie);

    let pm_powered = LegalAction::PlayCardPowered {
        hand_index: 0,
        card_id: CardId::from(CARD_PURE_MAGIC),
        mana_color: Some(BasicManaColor::Blue),
    };
    assert!(
        !enumerate_legal_actions_with_undo(&state, 0, &UndoStack::new())
            .actions
            .contains(&pm_powered),
        "1 Black die must not satisfy both Blue power cost and extra basic mana cost"
    );

    // With 2 Black dice, PureMagic powered is offered and succeeds, spending both dice.
    state.source.dice.push(make_die(DIE_BLACK_2, ManaColor::Black, true));
    let mut undo = UndoStack::new();
    apply_action(&mut state, &mut undo, pm_powered);
    assert!(state.players[0].pending.has_active());
    while state.players[0].pending.has_active() {
        apply_action(&mut state, &mut undo, LegalAction::ResolveChoice { choice_index: 0 });
    }
    assert_eq!(state.players[0].used_die_ids.len(), 2);
}
