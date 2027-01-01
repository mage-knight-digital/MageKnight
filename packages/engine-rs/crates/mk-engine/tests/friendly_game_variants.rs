//! Integration tests for #483 Variant: Friendly Game Rules.

use mk_data::cards::{
    CARD_ARYTHEA_MANA_PULL, CARD_FIREBALL, CARD_GOLDYX_CRYSTAL_JOY, CARD_MANA_STORM, CARD_MARCH,
    CARD_RAGE, CARD_RUSH_OF_ADRENALINE, CARD_SWIFTNESS, CARD_WOUND,
};
use mk_data::enemies::ENEMY_PROWLERS;
use mk_data::faction_tokens::ORB_OF_TWILIGHT;
use mk_data::offers::COMPETITIVE_SPELL_IDS;
use mk_data::scenarios::{
    full_conquest_2p, full_conquest_3p, solo_conquest, SCENARIO_FULL_CONQUEST_2P,
    SCENARIO_FULL_CONQUEST_3P, SCENARIO_SOLO_CONQUEST,
};
use mk_data::skills::{is_interactive_skill, SKILL_GOLDYX_SOURCE_OPENING};
use mk_data::tactics::TACTIC_MANA_SEARCH;
use mk_data::units::{UNIT_FIRE_MAGES, UNIT_ICE_MAGES};
use mk_engine::action_pipeline::apply_legal_action;
use mk_engine::legal_actions::enumerate_legal_actions;
use mk_engine::mana;
use mk_engine::movement::{execute_move, MoveError};
use mk_engine::setup::{
    apply_friendly_variants, create_multiplayer_game, create_solo_game_with_scenario,
};
use mk_engine::undo::UndoStack;
use mk_types::enums::{
    BasicManaColor, CombatPhase, EnemyColor, Hero, ManaColor, ManaSourceType, PvpBlockReason,
    RoundPhase, SiteType, Terrain, TimeOfDay, UnitState,
};
use mk_types::events::GameEvent;
use mk_types::hex::HexCoord;
use mk_types::ids::{
    CardId, EnemyTokenId, FactionTokenId, ModifierId, PlayerId, RuinsTokenId, SkillId, SourceDieId,
    TacticId, UnitId, UnitInstanceId,
};
use mk_types::legal_action::{LegalAction, ManaSourceInfo};
use mk_types::modifier::{
    ActiveModifier, ModifierDuration, ModifierEffect, ModifierScope, ModifierSource, RuleOverride,
};
use mk_types::pending::{ActivePending, CardManaSource, ChoiceResolution, SubsetSelectionKind};
use mk_types::scoring::ExpansionId;
use mk_types::state::{
    CombatState, FriendlyGameVariants, GameState, HexEnemy, HexState, ManaSource, ManaToken,
    ManaTokenSource, OwnedFactionToken, PlayerFlags, PlayerUnit, RuinsToken, Site, SourceDie,
    StoredManaDie,
};

const DIE_RED: &str = "die_red";
const DIE_GOLD: &str = "die_gold";
const DIE_GOLD_0: &str = "die_gold_0";
const DIE_GOLD_1: &str = "die_gold_1";
const DIE_RED_1: &str = "die_red_1";
const DIE_WHITE: &str = "die_white";
const UNIT_INST_FM: &str = "fm_1";
const UNIT_INST_IM: &str = "im_1";
const ALTAR_RED_TOKEN_ID: &str = "altar_red";
const MOD_ALLOW_GOLD_NIGHT: &str = "allow_gold_night";
const MOD_EXTRA_SOURCE_DIE: &str = "extra_source_die";

fn make_die(id: &str, color: ManaColor, time_of_day: TimeOfDay) -> SourceDie {
    SourceDie {
        id: SourceDieId::from(id),
        color,
        is_depleted: mana::is_depleted_for_time(color, time_of_day),
        taken_by_player_id: None,
    }
}

fn make_unit(instance_id: &str, unit_id: &str) -> PlayerUnit {
    PlayerUnit {
        instance_id: UnitInstanceId::from(instance_id),
        unit_id: UnitId::from(unit_id),
        level: 3,
        state: UnitState::Ready,
        wounded: false,
        poisoned: false,
        used_resistance_this_combat: false,
        used_ability_indices: Vec::new(),
        mana_token: None,
    }
}

fn make_hex(coord: HexCoord, terrain: Terrain, site: Option<Site>) -> HexState {
    HexState {
        coord,
        terrain,
        tile_id: mk_types::enums::TileId::StartingA,
        site,
        rampaging_enemies: arrayvec::ArrayVec::new(),
        enemies: arrayvec::ArrayVec::new(),
        ruins_token: None,
        shield_tokens: Vec::new(),
    }
}

fn make_site(site_type: SiteType, is_conquered: bool, owner: Option<&str>) -> Site {
    Site {
        site_type,
        owner: owner.map(PlayerId::from),
        is_conquered,
        is_burned: false,
        is_secret: false,
        city_color: (site_type == SiteType::City).then_some(BasicManaColor::White),
        mine_color: (site_type == SiteType::Mine).then_some(BasicManaColor::Blue),
        deep_mine_colors: None,
    }
}

fn apply(
    state: &mut GameState,
    undo: &mut UndoStack,
    player_idx: usize,
    action: &LegalAction,
) -> Vec<GameEvent> {
    let epoch = state.action_epoch;
    apply_legal_action(state, undo, player_idx, action, epoch)
        .unwrap_or_else(|e| panic!("action {action:?} failed: {e:?}"))
        .events
}

fn try_apply(
    state: &mut GameState,
    undo: &mut UndoStack,
    player_idx: usize,
    action: &LegalAction,
) -> Result<Vec<GameEvent>, mk_engine::action_pipeline::ApplyError> {
    let epoch = state.action_epoch;
    apply_legal_action(state, undo, player_idx, action, epoch).map(|r| r.events)
}

fn push_rule_override(state: &mut GameState, id: &str, rule: RuleOverride) {
    let player_id = state.players[0].id.clone();
    state.active_modifiers.push(ActiveModifier {
        id: ModifierId::from(id),
        source: ModifierSource::Card {
            card_id: CardId::from(CARD_RAGE),
            player_id: player_id.clone(),
        },
        duration: ModifierDuration::Turn,
        scope: ModifierScope::SelfScope,
        effect: ModifierEffect::RuleOverride { rule },
        created_at_round: state.round,
        created_by_player_id: player_id,
    });
}

fn setup_friendly_mana_solo(time_of_day: TimeOfDay, dice: Vec<SourceDie>) -> (GameState, UndoStack) {
    let mut cfg = full_conquest_2p();
    apply_friendly_variants(
        &mut cfg,
        FriendlyGameVariants {
            friendly_mana: true,
            ..Default::default()
        },
    );
    let mut state =
        create_solo_game_with_scenario(42, Hero::Arythea, cfg, SCENARIO_FULL_CONQUEST_2P);
    state.round_phase = RoundPhase::PlayerTurns;
    state.time_of_day = time_of_day;
    state.source.dice = dice;
    state.players[0].hand.clear();
    state.players[0].pure_mana.clear();
    state.players[0].crystals = Default::default();
    state.players[0].used_die_ids.clear();
    state.players[0].mana_draw_die_ids.clear();
    state.players[0].tactic_state.stored_mana_die = None;
    (state, UndoStack::new())
}

/// Configure `state` so the player has already used their 1 shared Source die budget this turn
/// (`DIE_WHITE`), while `DIE_RED` remains unused in the Source and `DIE_GOLD` is stored via
/// Mana Steal (spendable without consuming the shared budget).
fn setup_stored_gold_with_unused_red_in_source(time_of_day: TimeOfDay) -> (GameState, UndoStack) {
    let mut red_die = make_die(DIE_RED, ManaColor::Red, time_of_day);
    red_die.taken_by_player_id = None;
    let mut gold_die = make_die(DIE_GOLD, ManaColor::Gold, time_of_day);
    let mut spent_die = make_die(DIE_WHITE, ManaColor::White, time_of_day);
    let (mut state, undo) = setup_friendly_mana_solo(time_of_day, vec![]);
    let p0 = state.players[0].id.clone();
    gold_die.taken_by_player_id = Some(p0.clone());
    spent_die.taken_by_player_id = Some(p0);
    state.source.dice = vec![red_die, gold_die, spent_die];
    state.players[0]
        .used_die_ids
        .push(SourceDieId::from(DIE_WHITE));
    state.players[0]
        .flags
        .insert(PlayerFlags::USED_MANA_FROM_SOURCE);
    state.players[0].tactic_state.stored_mana_die = Some(StoredManaDie {
        die_id: SourceDieId::from(DIE_GOLD),
        color: ManaColor::Gold,
    });
    (state, undo)
}

fn pending_mana_select_payments(state: &GameState) -> Vec<Vec<CardManaSource>> {
    match state.players[0].pending.active.as_ref() {
        Some(ActivePending::Choice(choice)) => match &choice.resolution {
            ChoiceResolution::ManaSourceSelect { payments, .. } => payments
                .iter()
                .map(|p| p.sources().cloned().collect())
                .collect(),
            other => panic!("expected ManaSourceSelect, got {other:?}"),
        },
        other => panic!("expected Choice pending, got {other:?}"),
    }
}

fn payment_uses_die(sources: &[CardManaSource], die_id: &str) -> bool {
    sources.iter().any(|s| match s {
        CardManaSource::Spend(info) => {
            info.source_type == ManaSourceType::Die && info.die_id.as_deref() == Some(die_id)
        }
        _ => false,
    })
}

fn payment_uses_gold_token(sources: &[CardManaSource]) -> bool {
    sources.iter().any(|s| match s {
        CardManaSource::Spend(info) => {
            info.source_type == ManaSourceType::Token && info.color == ManaColor::Gold
        }
        _ => false,
    })
}

// =============================================================================
// Setup Combinations
// =============================================================================

#[test]
fn apply_friendly_variants_independent_and_combined_setup() {
    // 1. All 4 toggles enabled on full_conquest_2p
    let mut all_cfg = full_conquest_2p();
    apply_friendly_variants(
        &mut all_cfg,
        FriendlyGameVariants {
            no_interactive_spells: true,
            no_interactive_skills: true,
            no_pvp_combat: true,
            friendly_mana: true,
        },
    );
    let state = create_multiplayer_game(
        7,
        &[Hero::Arythea, Hero::Tovak],
        all_cfg,
        SCENARIO_FULL_CONQUEST_2P,
    );
    for id in COMPETITIVE_SPELL_IDS {
        assert!(
            !state.decks.spell_deck.iter().any(|c| c.as_str() == id),
            "competitive spell {id} must be removed from deck"
        );
        assert!(
            !state.offers.spells.iter().any(|c| c.as_str() == id),
            "competitive spell {id} must be removed from offer"
        );
    }
    for player in &state.players {
        assert!(
            player
                .remaining_hero_skills
                .iter()
                .all(|s| !is_interactive_skill(s.as_str())),
            "hero {} retained an interactive skill",
            player.id.as_str()
        );
    }
    assert!(!state.scenario_config.pvp_enabled);
    assert!(state.scenario_config.friendly_mana);

    // 2. Only friendly_mana enabled preserves spells, skills, and pvp_enabled
    let mut mana_only_cfg = full_conquest_2p();
    apply_friendly_variants(
        &mut mana_only_cfg,
        FriendlyGameVariants {
            friendly_mana: true,
            ..Default::default()
        },
    );
    let mana_only_state = create_multiplayer_game(
        7,
        &[Hero::Arythea, Hero::Tovak],
        mana_only_cfg,
        SCENARIO_FULL_CONQUEST_2P,
    );
    for id in COMPETITIVE_SPELL_IDS {
        let present = mana_only_state
            .decks
            .spell_deck
            .iter()
            .chain(mana_only_state.offers.spells.iter())
            .any(|c| c.as_str() == id);
        assert!(
            present,
            "competitive spell {id} must remain when only friendly_mana is set"
        );
    }
    for player in &mana_only_state.players {
        assert!(
            player
                .remaining_hero_skills
                .iter()
                .any(|s| is_interactive_skill(s.as_str())),
            "hero {} should retain its interactive skill",
            player.id.as_str()
        );
    }
    assert!(mana_only_state.scenario_config.pvp_enabled);
    assert!(mana_only_state.scenario_config.friendly_mana);

    // 3. Individual toggle independence: spells only, skills only, no-pvp only
    let mut spells_only = full_conquest_2p();
    apply_friendly_variants(
        &mut spells_only,
        FriendlyGameVariants {
            no_interactive_spells: true,
            ..Default::default()
        },
    );
    assert!(spells_only.remove_competitive_spells);
    assert!(!spells_only.remove_interactive_skills);
    assert!(spells_only.pvp_enabled);
    assert!(!spells_only.friendly_mana);

    let mut skills_only = full_conquest_2p();
    apply_friendly_variants(
        &mut skills_only,
        FriendlyGameVariants {
            no_interactive_skills: true,
            ..Default::default()
        },
    );
    assert!(!skills_only.remove_competitive_spells);
    assert!(skills_only.remove_interactive_skills);
    assert!(skills_only.pvp_enabled);
    assert!(!skills_only.friendly_mana);

    let mut no_pvp_only = full_conquest_2p();
    apply_friendly_variants(
        &mut no_pvp_only,
        FriendlyGameVariants {
            no_pvp_combat: true,
            ..Default::default()
        },
    );
    assert!(!no_pvp_only.remove_competitive_spells);
    assert!(!no_pvp_only.remove_interactive_skills);
    assert!(!no_pvp_only.pvp_enabled);
    assert!(!no_pvp_only.friendly_mana);

    // 4. Empty FriendlyGameVariants preserves stricter preset flags on solo_conquest
    let mut solo_cfg = solo_conquest();
    apply_friendly_variants(&mut solo_cfg, FriendlyGameVariants::default());
    assert!(solo_cfg.remove_competitive_spells);
    assert!(solo_cfg.remove_interactive_skills);
    assert!(!solo_cfg.pvp_enabled);
    assert!(!solo_cfg.friendly_mana);
    let solo_state =
        create_solo_game_with_scenario(1, Hero::Arythea, solo_cfg, SCENARIO_SOLO_CONQUEST);
    assert!(!solo_state.scenario_config.friendly_mana);
}

// =============================================================================
// Friendly Mana — Gold Die vs Gold Token, Multi-Cost & Night Exemption
// =============================================================================

#[test]
fn friendly_mana_gold_die_vs_gold_token_cards_units_buy_spell_and_night_exemption() {
    // --- A. Cards: Rage (Red), Swiftness (White), Crystal Joy (AnyBasic) ---
    // With shared Source [Red, Gold] + Gold token:
    // - Rage powered pauses for ManaSourceSelect with ONLY [Gold token, Red die] (NO Gold die!)
    let (mut state, mut undo) = setup_friendly_mana_solo(
        TimeOfDay::Day,
        vec![
            make_die(DIE_RED, ManaColor::Red, TimeOfDay::Day),
            make_die(DIE_GOLD, ManaColor::Gold, TimeOfDay::Day),
        ],
    );
    state.players[0].hand = vec![
        CardId::from(CARD_RAGE),
        CardId::from(CARD_SWIFTNESS),
        CardId::from(CARD_GOLDYX_CRYSTAL_JOY),
    ];
    state.players[0].pure_mana.push(ManaToken {
        color: ManaColor::Gold,
        source: ManaTokenSource::Effect,
        cannot_power_spells: false,
    });
    // Put in combat Attack phase so Rage powered (Attack 4) is playable.
    state.combat = Some(Box::new(CombatState {
        phase: CombatPhase::Attack,
        ..Default::default()
    }));

    apply(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardPowered {
            hand_index: 0,
            card_id: CardId::from(CARD_RAGE),
            mana_color: None,
        },
    );
    let rage_payments = pending_mana_select_payments(&state);
    assert_eq!(
        rage_payments.len(),
        2,
        "Rage must offer Gold token and Red die, excluding Gold die"
    );
    assert!(rage_payments.iter().any(|p| payment_uses_gold_token(p)));
    assert!(rage_payments.iter().any(|p| payment_uses_die(p, DIE_RED)));
    assert!(!rage_payments.iter().any(|p| payment_uses_die(p, DIE_GOLD)));

    // Without a Gold token, playing Rage powered auto-spends Red die (no choice) leaving Gold die unused.
    let (mut rage_no_token, mut rage_no_token_undo) = setup_friendly_mana_solo(
        TimeOfDay::Day,
        vec![
            make_die(DIE_RED, ManaColor::Red, TimeOfDay::Day),
            make_die(DIE_GOLD, ManaColor::Gold, TimeOfDay::Day),
        ],
    );
    rage_no_token.players[0].hand = vec![CardId::from(CARD_RAGE)];
    rage_no_token.combat = Some(Box::new(CombatState {
        phase: CombatPhase::Attack,
        ..Default::default()
    }));
    apply(
        &mut rage_no_token,
        &mut rage_no_token_undo,
        0,
        &LegalAction::PlayCardPowered {
            hand_index: 0,
            card_id: CardId::from(CARD_RAGE),
            mana_color: None,
        },
    );
    assert!(
        !rage_no_token.players[0].pending.has_active(),
        "Gold die is blocked, so Rage must auto-pay with Red die without a payment choice"
    );
    assert_eq!(
        rage_no_token.players[0].used_die_ids,
        vec![SourceDieId::from(DIE_RED)]
    );
    assert!(rage_no_token.source.dice[1].taken_by_player_id.is_none());

    // Stored Gold die (shared budget exhausted) while Red die is unused in Source:
    // - Rage (Red) CANNOT be powered with Gold die (neither enumerated nor directly playable)
    // - Swiftness (White) CAN be powered with Gold die
    // - Rush of Adrenaline (Either Red/Green) enumerates Green and NOT Red
    // - Crystal Joy (Blue) enumerates Blue and NOT Red/Green/White
    let (mut stored, mut stored_undo) = setup_stored_gold_with_unused_red_in_source(TimeOfDay::Day);
    stored.players[0].hand = vec![
        CardId::from(CARD_RAGE),
        CardId::from(CARD_SWIFTNESS),
        CardId::from(CARD_RUSH_OF_ADRENALINE),
        CardId::from(CARD_GOLDYX_CRYSTAL_JOY),
    ];
    let normal_actions = enumerate_legal_actions(&stored, 0).actions;
    let rush_colors: Vec<Option<BasicManaColor>> = normal_actions
        .iter()
        .filter_map(|a| match a {
            LegalAction::PlayCardPowered {
                hand_index: 2,
                mana_color,
                ..
            } => Some(*mana_color),
            _ => None,
        })
        .collect();
    assert!(!rush_colors.contains(&Some(BasicManaColor::Red)));
    assert!(rush_colors.contains(&Some(BasicManaColor::Green)));
    let joy_colors: Vec<Option<BasicManaColor>> = normal_actions
        .iter()
        .filter_map(|a| match a {
            LegalAction::PlayCardPowered {
                hand_index: 3,
                mana_color,
                ..
            } => Some(*mana_color),
            _ => None,
        })
        .collect();
    assert_eq!(joy_colors, vec![Some(BasicManaColor::Blue)]);

    stored.combat = Some(Box::new(CombatState {
        phase: CombatPhase::Attack,
        ..Default::default()
    }));
    let combat_actions = enumerate_legal_actions(&stored, 0).actions;
    let play_rage = LegalAction::PlayCardPowered {
        hand_index: 0,
        card_id: CardId::from(CARD_RAGE),
        mana_color: Some(BasicManaColor::Red),
    };
    let play_swiftness = LegalAction::PlayCardPowered {
        hand_index: 1,
        card_id: CardId::from(CARD_SWIFTNESS),
        mana_color: Some(BasicManaColor::White),
    };
    assert!(!combat_actions.contains(&play_rage));
    assert!(
        combat_actions.contains(&play_swiftness),
        "Swiftness (White) CAN be powered with Gold die because no White die is unused in Source"
    );
    assert!(try_apply(&mut stored, &mut stored_undo, 0, &play_rage).is_err());

    // Adding a Gold token restores Rage powered even while Red die is unused in Source!
    stored.players[0].pure_mana.push(ManaToken {
        color: ManaColor::Gold,
        source: ManaTokenSource::Effect,
        cannot_power_spells: false,
    });
    assert!(enumerate_legal_actions(&stored, 0)
        .actions
        .contains(&play_rage));
    apply(&mut stored, &mut stored_undo, 0, &play_rage);
    assert!(stored.players[0].pure_mana.is_empty(), "Gold token must be consumed");
    assert!(
        !stored.players[0].tactic_state.mana_steal_used_this_turn,
        "stored Gold die must remain untouched"
    );

    // --- B. Units: Fire Mages (Red ability 1) vs Ice Mages (Blue ability 2) ---
    let (mut unit_state, mut unit_undo) =
        setup_stored_gold_with_unused_red_in_source(TimeOfDay::Day);
    unit_state.players[0]
        .units
        .push(make_unit(UNIT_INST_FM, UNIT_FIRE_MAGES));
    unit_state.players[0]
        .units
        .push(make_unit(UNIT_INST_IM, UNIT_ICE_MAGES));
    unit_state.combat = Some(Box::new(CombatState {
        phase: CombatPhase::Attack,
        ..Default::default()
    }));
    let unit_actions = enumerate_legal_actions(&unit_state, 0).actions;
    let fm_red = LegalAction::ActivateUnit {
        unit_instance_id: UnitInstanceId::from(UNIT_INST_FM),
        ability_index: 1,
    };
    let im_blue = LegalAction::ActivateUnit {
        unit_instance_id: UnitInstanceId::from(UNIT_INST_IM),
        ability_index: 2,
    };
    assert!(
        !unit_actions.contains(&fm_red),
        "Fire Mages Red ability cannot use Gold die while unused Red die is in Source"
    );
    assert!(try_apply(&mut unit_state, &mut unit_undo, 0, &fm_red).is_err());
    assert!(
        unit_actions.contains(&im_blue),
        "Ice Mages Blue ability CAN use Gold die because no Blue die is in Source"
    );

    // Adding a Gold token allows Fire Mages Red ability using the Gold token.
    unit_state.players[0].pure_mana.push(ManaToken {
        color: ManaColor::Gold,
        source: ManaTokenSource::Effect,
        cannot_power_spells: false,
    });
    assert!(enumerate_legal_actions(&unit_state, 0).actions.contains(&fm_red));
    apply(&mut unit_state, &mut unit_undo, 0, &fm_red);
    assert!(unit_state.players[0].pure_mana.is_empty());
    assert!(!unit_state.players[0].tactic_state.mana_steal_used_this_turn);

    // --- C. BuySpell at conquered Mage Tower (Fireball, Red) ---
    let (mut buy_state, mut buy_undo) = setup_stored_gold_with_unused_red_in_source(TimeOfDay::Day);
    let tower_pos = HexCoord::new(0, 0);
    buy_state.players[0].position = Some(tower_pos);
    buy_state.map.hexes.insert(
        tower_pos.key(),
        make_hex(
            tower_pos,
            Terrain::Plains,
            Some(make_site(SiteType::MageTower, true, None)),
        ),
    );
    buy_state.players[0].flags.insert(PlayerFlags::IS_INTERACTING);
    buy_state.players[0].influence_points = 10;
    buy_state.offers.spells = vec![CardId::from(CARD_FIREBALL)];

    let buy_fireball = LegalAction::BuySpell {
        card_id: CardId::from(CARD_FIREBALL),
        offer_index: 0,
        mana_color: BasicManaColor::Red,
    };
    assert!(
        !enumerate_legal_actions(&buy_state, 0)
            .actions
            .contains(&buy_fireball),
        "BuySpell(Red) cannot use Gold die while unused Red die is in Source"
    );
    assert!(try_apply(&mut buy_state, &mut buy_undo, 0, &buy_fireball).is_err());

    // Gold token allows BuySpell(Red) while stored Gold die stays blocked/untouched.
    buy_state.players[0].pure_mana.push(ManaToken {
        color: ManaColor::Gold,
        source: ManaTokenSource::Effect,
        cannot_power_spells: false,
    });
    assert!(enumerate_legal_actions(&buy_state, 0)
        .actions
        .contains(&buy_fireball));
    apply(&mut buy_state, &mut buy_undo, 0, &buy_fireball);
    assert!(buy_state.players[0].pure_mana.is_empty());
    assert!(!buy_state.players[0].tactic_state.mana_steal_used_this_turn);

    // --- D. Night Exemption with AllowGoldAtNight ---
    let (mut night_state, mut night_undo) =
        setup_stored_gold_with_unused_red_in_source(TimeOfDay::Night);
    push_rule_override(&mut night_state, MOD_ALLOW_GOLD_NIGHT, RuleOverride::AllowGoldAtNight);
    night_state.players[0].hand = vec![CardId::from(CARD_RAGE)];
    night_state.combat = Some(Box::new(CombatState {
        phase: CombatPhase::Attack,
        ..Default::default()
    }));
    let night_rage = LegalAction::PlayCardPowered {
        hand_index: 0,
        card_id: CardId::from(CARD_RAGE),
        mana_color: Some(BasicManaColor::Red),
    };
    assert!(
        enumerate_legal_actions(&night_state, 0)
            .actions
            .contains(&night_rage),
        "During Night with AllowGoldAtNight, Friendly Mana imposes no restriction on Gold dice"
    );
    apply(&mut night_state, &mut night_undo, 0, &night_rage);
    assert!(night_state.players[0].tactic_state.mana_steal_used_this_turn);
}

#[test]
fn friendly_mana_multi_cost_extra_source_die_and_altar_tribute() {
    // 1. ExtraSourceDie + Source [Red, Gold]: spending Red die on Card 1 frees Gold die for Red on Card 2.
    let (mut state, mut undo) = setup_friendly_mana_solo(
        TimeOfDay::Day,
        vec![
            make_die(DIE_RED, ManaColor::Red, TimeOfDay::Day),
            make_die(DIE_GOLD, ManaColor::Gold, TimeOfDay::Day),
        ],
    );
    push_rule_override(&mut state, MOD_EXTRA_SOURCE_DIE, RuleOverride::ExtraSourceDie);
    state.players[0].hand = vec![CardId::from(CARD_RAGE), CardId::from(CARD_RAGE)];
    state.combat = Some(Box::new(CombatState {
        phase: CombatPhase::Attack,
        ..Default::default()
    }));

    apply(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardPowered {
            hand_index: 0,
            card_id: CardId::from(CARD_RAGE),
            mana_color: Some(BasicManaColor::Red),
        },
    );
    assert_eq!(state.players[0].used_die_ids, vec![SourceDieId::from(DIE_RED)]);

    // Now Red die is spent, so Gold die CAN power the second Rage!
    let second_rage = LegalAction::PlayCardPowered {
        hand_index: 0,
        card_id: CardId::from(CARD_RAGE),
        mana_color: Some(BasicManaColor::Red),
    };
    assert!(enumerate_legal_actions(&state, 0).actions.contains(&second_rage));
    apply(&mut state, &mut undo, 0, &second_rage);
    assert_eq!(
        state.players[0].used_die_ids,
        vec![SourceDieId::from(DIE_RED), SourceDieId::from(DIE_GOLD)]
    );

    // 2. AltarTribute (altar_red = [Red, Red, Red]):
    //    - With ExtraSourceDie + 1 Red crystal + Source [Red, Gold]: [Red_crystal, Red_die, Gold_die] IS valid!
    let altar_pos = HexCoord::new(0, 0);
    let (mut altar_ok, mut altar_ok_undo) = setup_friendly_mana_solo(
        TimeOfDay::Day,
        vec![
            make_die(DIE_RED, ManaColor::Red, TimeOfDay::Day),
            make_die(DIE_GOLD, ManaColor::Gold, TimeOfDay::Day),
        ],
    );
    push_rule_override(&mut altar_ok, MOD_EXTRA_SOURCE_DIE, RuleOverride::ExtraSourceDie);
    altar_ok.players[0].position = Some(altar_pos);
    altar_ok.players[0].crystals.red = 1;
    let mut ruins_hex = make_hex(
        altar_pos,
        Terrain::Plains,
        Some(make_site(SiteType::AncientRuins, false, None)),
    );
    ruins_hex.ruins_token = Some(RuinsToken {
        token_id: RuinsTokenId::from(ALTAR_RED_TOKEN_ID),
        is_revealed: true,
    });
    altar_ok.map.hexes.insert(altar_pos.key(), ruins_hex.clone());

    let enumerated_altar = enumerate_legal_actions(&altar_ok, 0)
        .actions
        .into_iter()
        .find(|a| matches!(a, LegalAction::AltarTribute { .. }))
        .expect("AltarTribute should be enumerated using Red_die + Gold_die + Red_crystal");
    apply(&mut altar_ok, &mut altar_ok_undo, 0, &enumerated_altar);
    assert_eq!(
        altar_ok.players[0].used_die_ids,
        vec![SourceDieId::from(DIE_RED), SourceDieId::from(DIE_GOLD)]
    );

    //    - With 2 Red tokens + Source [Red, Gold]: [Red_token, Red_token, Gold_die] MUST fail while Red_die stays unused!
    let (mut altar_bad, mut altar_bad_undo) = setup_friendly_mana_solo(
        TimeOfDay::Day,
        vec![
            make_die(DIE_RED, ManaColor::Red, TimeOfDay::Day),
            make_die(DIE_GOLD, ManaColor::Gold, TimeOfDay::Day),
        ],
    );
    altar_bad.players[0].position = Some(altar_pos);
    for _ in 0..2 {
        altar_bad.players[0].pure_mana.push(ManaToken {
            color: ManaColor::Red,
            source: ManaTokenSource::Effect,
            cannot_power_spells: false,
        });
    }
    altar_bad.map.hexes.insert(altar_pos.key(), ruins_hex);

    let invalid_altar = LegalAction::AltarTribute {
        mana_sources: vec![
            ManaSourceInfo {
                source_type: ManaSourceType::Token,
                color: ManaColor::Red,
                die_id: None,
            },
            ManaSourceInfo {
                source_type: ManaSourceType::Token,
                color: ManaColor::Red,
                die_id: None,
            },
            ManaSourceInfo {
                source_type: ManaSourceType::Die,
                color: ManaColor::Gold,
                die_id: Some(DIE_GOLD.to_string()),
            },
        ],
    };
    assert!(
        try_apply(&mut altar_bad, &mut altar_bad_undo, 0, &invalid_altar).is_err(),
        "AltarTribute must reject Gold die while an unused Red die remains in Source"
    );

    // Paying [Red_token, Red_token, Red_die] succeeds cleanly.
    let valid_altar = LegalAction::AltarTribute {
        mana_sources: vec![
            ManaSourceInfo {
                source_type: ManaSourceType::Token,
                color: ManaColor::Red,
                die_id: None,
            },
            ManaSourceInfo {
                source_type: ManaSourceType::Token,
                color: ManaColor::Red,
                die_id: None,
            },
            ManaSourceInfo {
                source_type: ManaSourceType::Die,
                color: ManaColor::Red,
                die_id: Some(DIE_RED.to_string()),
            },
        ],
    };
    apply(&mut altar_bad, &mut altar_bad_undo, 0, &valid_altar);
    assert_eq!(altar_bad.players[0].used_die_ids, vec![SourceDieId::from(DIE_RED)]);
}

#[test]
fn friendly_mana_reroll_and_reset_paths() {
    // 1. Mana Search omits Gold when a non-gold die is in Source; allows all when only Gold remains.
    let (mut ms_state, mut ms_undo) = setup_friendly_mana_solo(
        TimeOfDay::Day,
        vec![
            make_die(DIE_GOLD_0, ManaColor::Gold, TimeOfDay::Day),
            make_die(DIE_RED_1, ManaColor::Red, TimeOfDay::Day),
        ],
    );
    ms_state.players[0].selected_tactic = Some(TacticId::from(TACTIC_MANA_SEARCH));
    apply(&mut ms_state, &mut ms_undo, 0, &LegalAction::InitiateManaSearch);
    match ms_state.players[0].pending.active.as_ref() {
        Some(ActivePending::SubsetSelection(ss)) => match &ss.kind {
            SubsetSelectionKind::ManaSearch {
                rerollable_die_indices,
            } => {
                assert_eq!(
                    rerollable_die_indices,
                    &vec![1],
                    "only Red_1 may be rerolled while a non-gold die is in Source"
                );
            }
            other => panic!("expected ManaSearch subset, got {other:?}"),
        },
        other => panic!("expected SubsetSelection, got {other:?}"),
    }

    let (mut ms_all_gold, mut ms_all_gold_undo) = setup_friendly_mana_solo(
        TimeOfDay::Day,
        vec![
            make_die(DIE_GOLD_0, ManaColor::Gold, TimeOfDay::Day),
            make_die(DIE_GOLD_1, ManaColor::Gold, TimeOfDay::Day),
        ],
    );
    ms_all_gold.players[0].selected_tactic = Some(TacticId::from(TACTIC_MANA_SEARCH));
    apply(
        &mut ms_all_gold,
        &mut ms_all_gold_undo,
        0,
        &LegalAction::InitiateManaSearch,
    );
    match ms_all_gold.players[0].pending.active.as_ref() {
        Some(ActivePending::SubsetSelection(ss)) => match &ss.kind {
            SubsetSelectionKind::ManaSearch {
                rerollable_die_indices,
            } => {
                assert_eq!(
                    rerollable_die_indices,
                    &vec![0, 1],
                    "both Gold dice rerollable when no non-gold die exists"
                );
            }
            other => panic!("expected ManaSearch subset, got {other:?}"),
        },
        other => panic!("expected SubsetSelection, got {other:?}"),
    }

    // 2. Source Opening omits Gold when Red is in Source; allows both when only Gold remains.
    let (mut so_state, mut so_undo) = setup_friendly_mana_solo(
        TimeOfDay::Day,
        vec![
            make_die(DIE_GOLD_0, ManaColor::Gold, TimeOfDay::Day),
            make_die(DIE_RED_1, ManaColor::Red, TimeOfDay::Day),
        ],
    );
    so_state.players[0]
        .skills
        .push(SkillId::from(SKILL_GOLDYX_SOURCE_OPENING));
    apply(
        &mut so_state,
        &mut so_undo,
        0,
        &LegalAction::UseSkill {
            skill_id: SkillId::from(SKILL_GOLDYX_SOURCE_OPENING),
        },
    );
    match so_state.players[0].pending.active.as_ref() {
        Some(ActivePending::Choice(choice)) => match &choice.resolution {
            ChoiceResolution::SourceOpeningDieSelect { die_ids } => {
                assert_eq!(die_ids, &vec![SourceDieId::from(DIE_RED_1)]);
            }
            other => panic!("expected SourceOpeningDieSelect, got {other:?}"),
        },
        other => panic!("expected Choice, got {other:?}"),
    }

    let (mut so_all_gold, mut so_all_gold_undo) = setup_friendly_mana_solo(
        TimeOfDay::Day,
        vec![
            make_die(DIE_GOLD_0, ManaColor::Gold, TimeOfDay::Day),
            make_die(DIE_GOLD_1, ManaColor::Gold, TimeOfDay::Day),
        ],
    );
    so_all_gold.players[0]
        .skills
        .push(SkillId::from(SKILL_GOLDYX_SOURCE_OPENING));
    apply(
        &mut so_all_gold,
        &mut so_all_gold_undo,
        0,
        &LegalAction::UseSkill {
            skill_id: SkillId::from(SKILL_GOLDYX_SOURCE_OPENING),
        },
    );
    match so_all_gold.players[0].pending.active.as_ref() {
        Some(ActivePending::Choice(choice)) => match &choice.resolution {
            ChoiceResolution::SourceOpeningDieSelect { die_ids } => {
                assert_eq!(
                    die_ids,
                    &vec![SourceDieId::from(DIE_GOLD_0), SourceDieId::from(DIE_GOLD_1)]
                );
            }
            other => panic!("expected SourceOpeningDieSelect, got {other:?}"),
        },
        other => panic!("expected Choice, got {other:?}"),
    }

    // 3. Mana Pull (ManaDrawPowered { dice_count: 2 }): Step 1 forces Red_1; Step 2 allows Gold_0.
    let (mut mp_state, mut mp_undo) = setup_friendly_mana_solo(
        TimeOfDay::Day,
        vec![
            make_die(DIE_GOLD_0, ManaColor::Gold, TimeOfDay::Day),
            make_die(DIE_RED_1, ManaColor::Red, TimeOfDay::Day),
        ],
    );
    mp_state.players[0].hand = vec![CardId::from(CARD_ARYTHEA_MANA_PULL)];
    // Mana Pull is powered by White mana: give a White token so we pay with token and leave both dice in Source.
    mp_state.players[0].pure_mana.push(ManaToken {
        color: ManaColor::White,
        source: ManaTokenSource::Effect,
        cannot_power_spells: false,
    });
    apply(
        &mut mp_state,
        &mut mp_undo,
        0,
        &LegalAction::PlayCardPowered {
            hand_index: 0,
            card_id: CardId::from(CARD_ARYTHEA_MANA_PULL),
            mana_color: None,
        },
    );
    // Payment choice: White token vs Gold_0 die (no White die in Source); pick White token!
    let mp_payments = pending_mana_select_payments(&mp_state);
    let token_choice_idx = mp_payments
        .iter()
        .position(|p| {
            p.iter().any(|s| matches!(
                s,
                CardManaSource::Spend(info)
                    if info.source_type == ManaSourceType::Token && info.color == ManaColor::White
            ))
        })
        .expect("White token payment option must exist");
    apply(
        &mut mp_state,
        &mut mp_undo,
        0,
        &LegalAction::ResolveChoice {
            choice_index: token_choice_idx,
        },
    );

    // Step 1 auto-selects Red_1 (Gold_0 is blocked) and jumps directly to color choice for Red_1!
    match mp_state.players[0].pending.active.as_ref() {
        Some(ActivePending::Choice(choice)) => match &choice.resolution {
            ChoiceResolution::ManaDrawTakeDie { die_id, .. } => {
                assert_eq!(die_id.as_str(), DIE_RED_1, "Step 1 must force taking Red_1");
            }
            other => panic!("expected ManaDrawTakeDie for Red_1, got {other:?}"),
        },
        other => panic!("expected Choice, got {other:?}"),
    }
    apply(
        &mut mp_state,
        &mut mp_undo,
        0,
        &LegalAction::ResolveChoice { choice_index: 0 },
    );

    // Once Red_1 is taken (!is_in_source), only Gold_0 remains in Source, so Step 2 allows taking Gold_0!
    match mp_state.players[0].pending.active.as_ref() {
        Some(ActivePending::Choice(choice)) => match &choice.resolution {
            ChoiceResolution::ManaDrawTakeDie { die_id, .. } => {
                assert_eq!(
                    die_id.as_str(),
                    DIE_GOLD_0,
                    "Step 2 must now allow resetting Gold_0"
                );
            }
            other => panic!("expected ManaDrawTakeDie for Gold_0, got {other:?}"),
        },
        other => panic!("expected Choice, got {other:?}"),
    }

    // 4. Mana Storm powered (White Advanced Action) rerolls Red_1 while leaving Gold_0 untouched;
    //    rerolls both when only Gold remains.
    let (mut storm_state, mut storm_undo) = setup_friendly_mana_solo(
        TimeOfDay::Day,
        vec![
            make_die(DIE_GOLD_0, ManaColor::Gold, TimeOfDay::Day),
            make_die(DIE_RED_1, ManaColor::Red, TimeOfDay::Day),
        ],
    );
    let rng_before = storm_state.rng;
    storm_state.players[0].hand = vec![CardId::from(CARD_MANA_STORM)];
    storm_state.players[0].pure_mana.push(ManaToken {
        color: ManaColor::White,
        source: ManaTokenSource::Effect,
        cannot_power_spells: false,
    });
    apply(
        &mut storm_state,
        &mut storm_undo,
        0,
        &LegalAction::PlayCardPowered {
            hand_index: 0,
            card_id: CardId::from(CARD_MANA_STORM),
            mana_color: Some(BasicManaColor::White),
        },
    );
    // Pick the White token payment so both Source dice remain in Source.
    let storm_payments = pending_mana_select_payments(&storm_state);
    let token_idx = storm_payments
        .iter()
        .position(|p| {
            p.iter().all(|s| {
                matches!(s, CardManaSource::Spend(i) if i.source_type == ManaSourceType::Token)
            })
        })
        .expect("White token payment for Mana Storm must exist");
    apply(
        &mut storm_state,
        &mut storm_undo,
        0,
        &LegalAction::ResolveChoice {
            choice_index: token_idx,
        },
    );

    assert_eq!(
        storm_state.source.dice[0].color,
        ManaColor::Gold,
        "Gold_0 must remain untouched"
    );
    let mut expected_rng = rng_before;
    let mut expected_source = ManaSource {
        dice: vec![make_die(DIE_RED_1, ManaColor::Red, TimeOfDay::Day)],
    };
    mana::reroll_die(
        &mut expected_source,
        &SourceDieId::from(DIE_RED_1),
        TimeOfDay::Day,
        &mut expected_rng,
    );
    assert_eq!(
        storm_state.rng, expected_rng,
        "Mana Storm powered must reroll only Red_1"
    );
    assert_eq!(storm_state.source.dice[1].color, expected_source.dice[0].color);

    let (mut storm_all_gold, mut storm_all_gold_undo) = setup_friendly_mana_solo(
        TimeOfDay::Day,
        vec![
            make_die(DIE_GOLD_0, ManaColor::Gold, TimeOfDay::Day),
            make_die(DIE_GOLD_1, ManaColor::Gold, TimeOfDay::Day),
        ],
    );
    let rng_gold_before = storm_all_gold.rng;
    storm_all_gold.players[0].hand = vec![CardId::from(CARD_MANA_STORM)];
    storm_all_gold.players[0].pure_mana.push(ManaToken {
        color: ManaColor::White,
        source: ManaTokenSource::Effect,
        cannot_power_spells: false,
    });
    apply(
        &mut storm_all_gold,
        &mut storm_all_gold_undo,
        0,
        &LegalAction::PlayCardPowered {
            hand_index: 0,
            card_id: CardId::from(CARD_MANA_STORM),
            mana_color: Some(BasicManaColor::White),
        },
    );
    let storm_gold_payments = pending_mana_select_payments(&storm_all_gold);
    let gold_token_idx = storm_gold_payments
        .iter()
        .position(|p| {
            p.iter().all(|s| {
                matches!(s, CardManaSource::Spend(i) if i.source_type == ManaSourceType::Token)
            })
        })
        .expect("White token payment for Mana Storm must exist");
    apply(
        &mut storm_all_gold,
        &mut storm_all_gold_undo,
        0,
        &LegalAction::ResolveChoice {
            choice_index: gold_token_idx,
        },
    );

    let mut expected_gold_rng = rng_gold_before;
    let mut expected_gold_source = ManaSource {
        dice: vec![
            make_die(DIE_GOLD_0, ManaColor::Gold, TimeOfDay::Day),
            make_die(DIE_GOLD_1, ManaColor::Gold, TimeOfDay::Day),
        ],
    };
    mana::reroll_die(
        &mut expected_gold_source,
        &SourceDieId::from(DIE_GOLD_0),
        TimeOfDay::Day,
        &mut expected_gold_rng,
    );
    mana::reroll_die(
        &mut expected_gold_source,
        &SourceDieId::from(DIE_GOLD_1),
        TimeOfDay::Day,
        &mut expected_gold_rng,
    );
    assert_eq!(
        storm_all_gold.rng, expected_gold_rng,
        "Mana Storm powered must reroll both Gold dice when no non-gold die exists"
    );

    // 5. Orb of Twilight (Shades of Tezla): cannot flip Gold->Black while non-gold die is in Source;
    //    CAN flip Gold->Black when only Gold dice remain.
    let (mut orb_blocked, mut orb_blocked_undo) = setup_friendly_mana_solo(
        TimeOfDay::Day,
        vec![
            make_die(DIE_GOLD_0, ManaColor::Gold, TimeOfDay::Day),
            make_die(DIE_RED_1, ManaColor::Red, TimeOfDay::Day),
        ],
    );
    orb_blocked
        .scenario_config
        .enabled_expansions
        .push(ExpansionId::ShadesOfTezla);
    orb_blocked.players[0].faction_tokens.push(OwnedFactionToken {
        token_id: FactionTokenId::from(ORB_OF_TWILIGHT),
        acquired_this_turn: false,
    });
    let orb_action = LegalAction::UseFactionToken {
        token_id: FactionTokenId::from(ORB_OF_TWILIGHT),
    };
    assert!(
        !enumerate_legal_actions(&orb_blocked, 0)
            .actions
            .contains(&orb_action),
        "Orb of Twilight cannot reset Gold die while non-gold die is in Source"
    );
    assert!(try_apply(&mut orb_blocked, &mut orb_blocked_undo, 0, &orb_action).is_err());

    let (mut orb_ok, mut orb_ok_undo) = setup_friendly_mana_solo(
        TimeOfDay::Day,
        vec![
            make_die(DIE_GOLD_0, ManaColor::Gold, TimeOfDay::Day),
            make_die(DIE_GOLD_1, ManaColor::Gold, TimeOfDay::Day),
        ],
    );
    orb_ok
        .scenario_config
        .enabled_expansions
        .push(ExpansionId::ShadesOfTezla);
    orb_ok.players[0].faction_tokens.push(OwnedFactionToken {
        token_id: FactionTokenId::from(ORB_OF_TWILIGHT),
        acquired_this_turn: false,
    });
    assert!(enumerate_legal_actions(&orb_ok, 0)
        .actions
        .contains(&orb_action));
    apply(&mut orb_ok, &mut orb_ok_undo, 0, &orb_action);
    assert_eq!(orb_ok.source.dice[0].color, ManaColor::Black);
    assert!(orb_ok.source.dice[0].is_depleted);
}

// =============================================================================
// No PvP Combat — Pass-Through, Forced Withdrawal, Exemptions & Keep Block
// =============================================================================

fn setup_no_pvp_3p() -> (GameState, UndoStack) {
    let mut cfg = full_conquest_3p();
    apply_friendly_variants(
        &mut cfg,
        FriendlyGameVariants {
            no_pvp_combat: true,
            ..Default::default()
        },
    );
    let mut state = create_multiplayer_game(
        11,
        &[Hero::Arythea, Hero::Tovak, Hero::Goldyx],
        cfg,
        SCENARIO_FULL_CONQUEST_3P,
    );
    state.round_phase = RoundPhase::PlayerTurns;
    state.current_player_index = 1; // P1's turn
    let origin = HexCoord::new(0, 0);
    let glade = HexCoord::new(1, 0);
    let mine = HexCoord::new(2, 0);
    state
        .map
        .hexes
        .insert(origin.key(), make_hex(origin, Terrain::Plains, None));
    state.map.hexes.insert(
        glade.key(),
        make_hex(
            glade,
            Terrain::Forest,
            Some(make_site(SiteType::MagicalGlade, false, None)),
        ),
    );
    state.map.hexes.insert(
        mine.key(),
        make_hex(
            mine,
            Terrain::Hills,
            Some(make_site(SiteType::Mine, false, None)),
        ),
    );
    state.players[0].position = Some(glade);
    state.players[1].position = Some(origin);
    state.players[2].position = Some(mine);
    state.players[1].hand = vec![CardId::from(CARD_MARCH), CardId::from(CARD_WOUND)];
    state.players[1].deck = vec![CardId::from(CARD_RAGE), CardId::from(CARD_SWIFTNESS)];
    state.players[1].move_points = 10;
    state.players[1]
        .flags
        .insert(PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN);
    (state, UndoStack::new())
}

#[test]
fn no_pvp_combat_passthrough_multi_step_forced_withdrawal_and_glade_mine_anti_exploit() {
    let origin = HexCoord::new(0, 0);
    let glade = HexCoord::new(1, 0);
    let mine = HexCoord::new(2, 0);

    // Part A: EndTurn forced withdrawal
    let (mut state, mut undo) = setup_no_pvp_3p();
    apply(
        &mut state,
        &mut undo,
        1,
        &LegalAction::Move {
            target: glade,
            cost: 3,
        },
    );
    apply(
        &mut state,
        &mut undo,
        1,
        &LegalAction::Move {
            target: mine,
            cost: 3,
        },
    );
    assert_eq!(state.players[1].position, Some(mine));
    assert_eq!(state.players[1].turn_move_history, vec![origin, glade, mine]);

    let actions_at_mine = enumerate_legal_actions(&state, 1).actions;
    assert!(!actions_at_mine.contains(&LegalAction::BeginInteraction));
    assert!(!actions_at_mine.contains(&LegalAction::EnterSite));
    assert!(!actions_at_mine.contains(&LegalAction::DeclareRest));
    assert!(
        !actions_at_mine
            .iter()
            .any(|a| matches!(a, LegalAction::InitiatePvp { .. })),
        "InitiatePvp must never be enumerated when no_pvp_combat is active"
    );
    assert!(try_apply(&mut state, &mut undo, 1, &LegalAction::BeginInteraction).is_err());
    assert!(try_apply(&mut state, &mut undo, 1, &LegalAction::EnterSite).is_err());
    assert!(try_apply(&mut state, &mut undo, 1, &LegalAction::DeclareRest).is_err());
    assert!(actions_at_mine.contains(&LegalAction::EndTurn));

    let p1_id = state.players[1].id.clone();
    let events = apply(&mut state, &mut undo, 1, &LegalAction::EndTurn);

    assert_eq!(state.players[1].position, Some(origin));
    assert!(state.players[1].turn_move_history.is_empty());
    // Started with 1 wound in hand + 2 wounds from Forced Withdrawal = 3 wounds across all zones
    let total_wounds = state.players[1]
        .hand
        .iter()
        .chain(state.players[1].discard.iter())
        .chain(state.players[1].deck.iter())
        .filter(|c| c.as_str() == CARD_WOUND)
        .count();
    assert_eq!(
        total_wounds, 3,
        "must take 2 wounds from Forced Withdrawal and 0 Glade healing"
    );
    assert_eq!(state.players[1].crystals.blue, 0, "must gain 0 Mine crystals");
    assert!(events.iter().any(|e| matches!(
        e,
        GameEvent::PlayerMoved { player_id, from, to }
            if *player_id == p1_id && *from == mine && *to == origin
    )));
    let wound_events = events
        .iter()
        .filter(|e| matches!(e, GameEvent::WoundTaken { player_id, .. } if *player_id == p1_id))
        .count();
    assert_eq!(wound_events, 2, "must emit 2 WoundTaken events");

    // Part B: ForfeitTurn forced withdrawal also backtracks with 2 wounds and 0 Glade/Mine benefits
    let (mut f_state, mut f_undo) = setup_no_pvp_3p();
    apply(
        &mut f_state,
        &mut f_undo,
        1,
        &LegalAction::Move {
            target: glade,
            cost: 3,
        },
    );
    apply(
        &mut f_state,
        &mut f_undo,
        1,
        &LegalAction::Move {
            target: mine,
            cost: 3,
        },
    );
    f_state.players[1].hand.clear();
    f_state.players[1].deck.clear();
    f_state.end_of_round_announced_by = Some(f_state.players[0].id.clone());

    let forfeit_events = apply(&mut f_state, &mut f_undo, 1, &LegalAction::ForfeitTurn);
    assert_eq!(f_state.players[1].position, Some(origin));
    assert!(f_state.players[1].turn_move_history.is_empty());
    assert_eq!(
        f_state.players[1]
            .hand
            .iter()
            .filter(|c| c.as_str() == CARD_WOUND)
            .count(),
        2
    );
    assert_eq!(f_state.players[1].crystals.blue, 0);
    assert!(forfeit_events.iter().any(|e| matches!(
        e,
        GameEvent::PlayerMoved { player_id, from, to }
            if *player_id == p1_id && *from == mine && *to == origin
    )));
    assert_eq!(
        forfeit_events
            .iter()
            .filter(|e| matches!(e, GameEvent::WoundTaken { player_id, .. } if *player_id == p1_id))
            .count(),
        2
    );
}

#[test]
fn no_pvp_combat_portal_conquered_city_exemption_unconquered_city_and_keep_block() {
    let mut cfg = full_conquest_2p();
    apply_friendly_variants(
        &mut cfg,
        FriendlyGameVariants {
            no_pvp_combat: true,
            ..Default::default()
        },
    );

    // 1. Open Portal: 0 withdrawal, 0 wounds
    let mut portal_state = create_multiplayer_game(
        19,
        &[Hero::Arythea, Hero::Tovak],
        cfg.clone(),
        SCENARIO_FULL_CONQUEST_2P,
    );
    portal_state.round_phase = RoundPhase::PlayerTurns;
    let portal = HexCoord::new(0, 0);
    portal_state.portal_closed = false;
    portal_state.map.hexes.insert(
        portal.key(),
        make_hex(
            portal,
            Terrain::Plains,
            Some(make_site(SiteType::Portal, false, None)),
        ),
    );
    portal_state.players[0].position = Some(portal);
    portal_state.players[1].position = Some(portal);
    portal_state.players[0]
        .flags
        .insert(PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN);
    portal_state.players[0].turn_move_history = vec![HexCoord::new(1, 0), portal];
    let mut portal_undo = UndoStack::new();
    apply(&mut portal_state, &mut portal_undo, 0, &LegalAction::EndTurn);
    assert_eq!(portal_state.players[0].position, Some(portal));
    assert_eq!(portal_state.players[0].wounds_received_this_turn.hand, 0);

    // 2. Conquered City: BeginInteraction legal, 0 withdrawal, 0 wounds
    let mut city_state = create_multiplayer_game(
        20,
        &[Hero::Arythea, Hero::Tovak],
        cfg.clone(),
        SCENARIO_FULL_CONQUEST_2P,
    );
    city_state.round_phase = RoundPhase::PlayerTurns;
    let city = HexCoord::new(0, 0);
    city_state.map.hexes.insert(
        city.key(),
        make_hex(
            city,
            Terrain::Plains,
            Some(make_site(SiteType::City, true, None)),
        ),
    );
    city_state.players[0].position = Some(city);
    city_state.players[1].position = Some(city);
    city_state.players[0]
        .flags
        .insert(PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN);
    city_state.players[0].turn_move_history = vec![HexCoord::new(1, 0), city];
    let city_actions = enumerate_legal_actions(&city_state, 0).actions;
    assert!(city_actions.contains(&LegalAction::BeginInteraction));
    let mut city_undo = UndoStack::new();
    apply(&mut city_state, &mut city_undo, 0, &LegalAction::EndTurn);
    assert_eq!(city_state.players[0].position, Some(city));
    assert_eq!(city_state.players[0].wounds_received_this_turn.hand, 0);

    // 3. Unconquered City occupied by nobody still assaults normally
    let mut assault_state = create_multiplayer_game(
        21,
        &[Hero::Arythea, Hero::Tovak],
        cfg.clone(),
        SCENARIO_FULL_CONQUEST_2P,
    );
    assault_state.round_phase = RoundPhase::PlayerTurns;
    let start = HexCoord::new(0, 0);
    let unconquered_city = HexCoord::new(1, 0);
    assault_state
        .map
        .hexes
        .insert(start.key(), make_hex(start, Terrain::Plains, None));
    let mut city_hex = make_hex(
        unconquered_city,
        Terrain::Plains,
        Some(make_site(SiteType::City, false, None)),
    );
    city_hex.enemies.push(HexEnemy {
        token_id: EnemyTokenId::from(format!("{ENEMY_PROWLERS}_1")),
        color: EnemyColor::Gray,
        is_revealed: true,
    });
    assault_state.map.hexes.insert(unconquered_city.key(), city_hex);
    assault_state.players[0].position = Some(start);
    assault_state.players[1].position = Some(HexCoord::new(3, 0));
    assault_state.players[0].move_points = 5;
    let move_res = execute_move(&mut assault_state, 0, unconquered_city).unwrap();
    assert!(move_res.assault);
    assert!(assault_state.combat.is_some());

    // 4. Owner-occupied Keep stays blocked when !pvp_enabled
    let mut keep_state = create_multiplayer_game(
        22,
        &[Hero::Arythea, Hero::Tovak],
        cfg.clone(),
        SCENARIO_FULL_CONQUEST_2P,
    );
    keep_state.round_phase = RoundPhase::PlayerTurns;
    let keep_hex = HexCoord::new(1, 0);
    let owner_id = keep_state.players[1].id.clone();
    keep_state
        .map
        .hexes
        .insert(start.key(), make_hex(start, Terrain::Plains, None));
    keep_state.map.hexes.insert(
        keep_hex.key(),
        make_hex(
            keep_hex,
            Terrain::Hills,
            Some(make_site(SiteType::Keep, true, Some(owner_id.as_str()))),
        ),
    );
    keep_state.players[0].position = Some(start);
    keep_state.players[1].position = Some(keep_hex);
    keep_state.players[0].move_points = 5;
    assert_eq!(
        execute_move(&mut keep_state, 0, keep_hex).unwrap_err(),
        MoveError::PvpKeepBlocked(PvpBlockReason::PvpDisabledByScenario)
    );
    assert!(!enumerate_legal_actions(&keep_state, 0)
        .actions
        .iter()
        .any(|a| matches!(a, LegalAction::Move { target, .. } if *target == keep_hex)));

    // 5. Absent-owner Keep still assaults normally under !pvp_enabled
    keep_state.players[1].position = Some(HexCoord::new(3, 0));
    let absent_keep_res = execute_move(&mut keep_state, 0, keep_hex).unwrap();
    assert!(absent_keep_res.assault);
    assert!(keep_state.combat.is_some());
}

#[test]
fn no_pvp_combat_competitive_conquest_still_crowns_winner_on_round_limit() {
    let mut cfg = mk_data::scenarios::full_conquest_2p();
    apply_friendly_variants(
        &mut cfg,
        FriendlyGameVariants {
            no_pvp_combat: true,
            ..Default::default()
        },
    );
    assert!(!cfg.pvp_enabled);

    let mut state = create_multiplayer_game(
        99,
        &[Hero::Arythea, Hero::Tovak],
        cfg,
        SCENARIO_FULL_CONQUEST_2P,
    );
    let mut undo = UndoStack::new();
    let p0_id = state.players[0].id.clone();
    let p1_id = state.players[1].id.clone();
    let total_rounds = state.scenario_config.total_rounds;
    state.round = total_rounds;
    state.round_phase = RoundPhase::PlayerTurns;
    state.turn_order = vec![p1_id.clone(), p0_id.clone()];
    state.end_of_round_announced_by = Some(p1_id);
    state.players_with_final_turn = vec![p0_id.clone()];
    state.current_player_index = 1;
    state.players[0].fame = 2;
    state.players[1].fame = 0;
    state.players[0].hand.clear();
    state.players[0].deck.clear();
    state.players[0]
        .flags
        .insert(PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN);

    apply(&mut state, &mut undo, 0, &LegalAction::EndTurn);

    assert!(state.game_ended);
    let result = state
        .final_score_result
        .as_ref()
        .expect("final score result should be populated");
    assert_eq!(result.objective_completed, Some(false));
    assert_eq!(state.winning_player_id.as_ref(), Some(&p0_id));
}

