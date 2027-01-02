//! Behavioral proof for Arythea's Invocation immediate-spend enforcement (#1481).

use mk_data::cards::{
    CARD_BLOOD_OF_ANCIENTS, CARD_BLOOD_RAGE, CARD_CIRCLET_OF_PROFICIENCY, CARD_CRYSTALLIZE,
    CARD_EMERALD_RING, CARD_EXPOSE, CARD_FIREBALL, CARD_GOLDYX_CRYSTAL_JOY, CARD_MAGIC_TALENT,
    CARD_MANA_BOLT, CARD_MARCH, CARD_MYSTERIOUS_BOX, CARD_PURE_MAGIC, CARD_RAGE, CARD_RESTORATION,
    CARD_RUBY_RING, CARD_SONG_OF_WIND, CARD_STAMINA, CARD_SWIFTNESS, CARD_WOUND,
};
use mk_data::enemies::ENEMY_PROWLERS;
use mk_data::scenarios::{first_reconnaissance_2p, SCENARIO_FIRST_RECONNAISSANCE_2P};
use mk_data::skills::{
    SKILL_ARYTHEA_INVOCATION, SKILL_ARYTHEA_POLARIZATION, SKILL_BRAEVALAR_SECRET_WAYS,
    SKILL_KRANG_ARCANE_DISGUISE, SKILL_KRANG_REGENERATE, SKILL_TOVAK_MANA_OVERLOAD,
};
use mk_data::units::UNIT_ALTEM_MAGES;
use mk_engine::action_pipeline::apply_legal_action;
use mk_engine::legal_actions::{enumerate_legal_actions, enumerate_legal_actions_with_undo};
use mk_engine::setup::{create_multiplayer_game, create_solo_game, place_initial_tiles};
use mk_engine::undo::UndoStack;
use mk_types::enums::{
    BasicManaColor, CombatPhase, Hero, MagicalSealsVariant, ManaColor, ManaSourceType, RoundPhase,
    SiteType, TimeOfDay, UnitState,
};
use mk_types::ids::{
    CardId, CombatInstanceId, EnemyId, RuinsTokenId, SkillId, SourceDieId, UnitId, UnitInstanceId,
};
use mk_types::legal_action::{LegalAction, ManaSourceInfo};
use mk_types::pending::{ActivePending, ChoiceResolution};
use mk_types::rng::RngState;
use mk_types::state::{
    CombatEnemy, CombatEnemyOrigin, CombatState, CompetitiveVariantsConfig, GameState,
    LiberationSite, MagicalSeal, ManaToken, ManaTokenSource, PlayerFlags, PlayerUnit, RuinsToken,
    Site, SourceDie,
};

const RUINS_ALTAR_RED: &str = "altar_red";
const RUINS_ALTAR_GREEN: &str = "altar_green";

fn solo_invocation_state(time: TimeOfDay) -> (GameState, UndoStack) {
    let mut state = create_solo_game(42, Hero::Arythea);
    place_initial_tiles(&mut state);
    state.round_phase = RoundPhase::PlayerTurns;
    state.time_of_day = time;
    state.source.dice.clear();
    state.players[0]
        .skills
        .push(SkillId::from(SKILL_ARYTHEA_INVOCATION));
    state.players[0].hand.clear();
    (state, UndoStack::new())
}

fn enter_simple_combat(state: &mut GameState, phase: CombatPhase, night_mana_rules: bool) {
    state.combat = Some(Box::new(CombatState {
        phase,
        night_mana_rules,
        enemies: vec![CombatEnemy {
            instance_id: CombatInstanceId::from("enemy_0"),
            enemy_id: EnemyId::from(ENEMY_PROWLERS),
            is_blocked: false,
            is_defeated: false,
            damage_assigned: false,
            is_required_for_conquest: false,
            summoned_by_instance_id: None,
            is_summoner_hidden: false,
            attacks_blocked: vec![false],
            attacks_damage_assigned: vec![false],
            attacks_cancelled: vec![false],
            origin: CombatEnemyOrigin::EncounterOnly { token_id: None },
        }],
        ..CombatState::default()
    }));
}

fn apply(state: &mut GameState, undo: &mut UndoStack, player_idx: usize, action: &LegalAction) {
    let epoch = state.action_epoch;
    apply_legal_action(state, undo, player_idx, action, epoch)
        .unwrap_or_else(|err| panic!("expected {action:?} to succeed, got {err:?}"));
}

#[test]
fn unspendable_wound_or_single_card_blocks_invocation_without_burning_cooldown() {
    let (mut state, mut undo) = solo_invocation_state(TimeOfDay::Day);
    state.players[0].hand = vec![CardId::from(CARD_WOUND)];

    let actions = enumerate_legal_actions(&state, 0).actions;
    assert!(
        !actions.iter().any(|a| matches!(
            a,
            LegalAction::UseSkill { skill_id } if skill_id.as_str() == SKILL_ARYTHEA_INVOCATION
        )),
        "lone Wound with no consumer must not enumerate Invocation"
    );

    let epoch = state.action_epoch;
    let err = apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::UseSkill {
            skill_id: SkillId::from(SKILL_ARYTHEA_INVOCATION),
        },
        epoch,
    );
    assert!(err.is_err(), "direct apply_use_skill must reject unspendable Invocation");
    assert!(
        state.players[0].skill_cooldowns.used_this_turn.is_empty(),
        "rejected Invocation must not consume turn cooldown"
    );
    assert_eq!(state.players[0].hand, vec![CardId::from(CARD_WOUND)]);

    // Lone March cannot power itself after being discarded.
    state.players[0].hand = vec![CardId::from(CARD_MARCH)];
    assert!(
        !enumerate_legal_actions(&state, 0).actions.iter().any(|a| matches!(
            a,
            LegalAction::UseSkill { skill_id } if skill_id.as_str() == SKILL_ARYTHEA_INVOCATION
        )),
        "lone March must not enumerate Invocation"
    );

    // Duplicate March: only (March, Green) is spendable → auto-executes into Immediate Green.
    state.players[0].hand = vec![CardId::from(CARD_MARCH), CardId::from(CARD_MARCH)];
    apply(
        &mut state,
        &mut undo,
        0,
        &LegalAction::UseSkill {
            skill_id: SkillId::from(SKILL_ARYTHEA_INVOCATION),
        },
    );
    assert!(
        !state.players[0].pending.has_active(),
        "single spendable Invocation option (March -> Green) should auto-execute"
    );
    assert_eq!(state.players[0].hand, vec![CardId::from(CARD_MARCH)]);
    assert_eq!(state.players[0].pure_mana.len(), 1);
    assert_eq!(state.players[0].pure_mana[0].color, ManaColor::Green);
    assert_eq!(state.players[0].pure_mana[0].source, ManaTokenSource::Immediate);
}

#[test]
fn immediate_spend_lock_blocks_unrelated_actions_cross_player_returns_and_supports_undo() {
    let mut state = create_multiplayer_game(
        42,
        &[Hero::Arythea, Hero::Tovak],
        first_reconnaissance_2p(),
        SCENARIO_FIRST_RECONNAISSANCE_2P,
    );
    place_initial_tiles(&mut state);
    state.round_phase = RoundPhase::PlayerTurns;
    state.time_of_day = TimeOfDay::Day;
    state.source.dice.clear();
    state.players[0]
        .skills
        .push(SkillId::from(SKILL_ARYTHEA_INVOCATION));
    state.players[0].hand = vec![CardId::from(CARD_MARCH), CardId::from(CARD_MARCH)];
    state.players[0].move_points = 4;
    // Place an interactive skill owned by player 0 in center so player 1 could normally return it.
    state.active_modifiers.push(mk_types::modifier::ActiveModifier {
        id: mk_types::ids::ModifierId::from("mo_center"),
        source: mk_types::modifier::ModifierSource::Skill {
            skill_id: SkillId::from(SKILL_TOVAK_MANA_OVERLOAD),
            player_id: state.players[0].id.clone(),
        },
        duration: mk_types::modifier::ModifierDuration::Turn,
        scope: mk_types::modifier::ModifierScope::OtherPlayers,
        effect: mk_types::modifier::ModifierEffect::RuleOverride {
            rule: mk_types::modifier::RuleOverride::AllowGoldAtNight,
        },
        created_at_round: 1,
        created_by_player_id: state.players[0].id.clone(),
    });
    state.players[0]
        .skill_cooldowns
        .active_until_next_turn
        .push(SkillId::from(SKILL_TOVAK_MANA_OVERLOAD));

    let mut undo = UndoStack::new();
    apply(
        &mut state,
        &mut undo,
        0,
        &LegalAction::UseSkill {
            skill_id: SkillId::from(SKILL_ARYTHEA_INVOCATION),
        },
    );
    assert!(state.players[0].has_immediate_spend_mana());

    let p0_actions = enumerate_legal_actions_with_undo(&state, 0, &undo).actions;
    assert!(
        p0_actions
            .iter()
            .any(|a| matches!(a, LegalAction::PlayCardPowered { .. })),
        "powered March must be available to spend Immediate Green"
    );
    assert!(
        p0_actions.contains(&LegalAction::Undo),
        "Undo must remain available in immediate-spend mode"
    );
    assert!(
        !p0_actions.iter().any(|a| matches!(
            a,
            LegalAction::Move { .. }
                | LegalAction::Explore { .. }
                | LegalAction::PlayCardSideways { .. }
                | LegalAction::PlayCardBasic { .. }
                | LegalAction::EndTurn
                | LegalAction::DeclareRest
        )),
        "unrelated turn actions must be blocked while holding Immediate mana: {p0_actions:?}"
    );

    // Non-active player must not interrupt with out-of-turn ReturnInteractiveSkill.
    assert!(
        enumerate_legal_actions(&state, 1).actions.is_empty(),
        "non-active player must be blocked while active player holds Immediate mana"
    );

    // Pipeline parity: direct EndTurn call must fail without mutating state.
    let epoch = state.action_epoch;
    assert!(
        apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndTurn, epoch).is_err(),
        "direct EndTurn must be rejected by pipeline parity guard"
    );
    assert!(state.players[0].has_immediate_spend_mana());

    // Undo cleanly reverts Invocation and restores hand & cooldown.
    apply(&mut state, &mut undo, 0, &LegalAction::Undo);
    assert!(!state.players[0].has_immediate_spend_mana());
    assert_eq!(
        state.players[0].hand,
        vec![CardId::from(CARD_MARCH), CardId::from(CARD_MARCH)]
    );
    assert!(state.players[0].skill_cooldowns.used_this_turn.is_empty());
}

#[test]
fn immediate_token_spent_before_older_normal_token_and_mana_source_select_cannot_evade() {
    let (mut state, mut undo) = solo_invocation_state(TimeOfDay::Day);
    // Pre-existing turn-lasting Green token + Green crystal + Green Source die.
    state.players[0].pure_mana.push(ManaToken {
        color: ManaColor::Green,
        source: ManaTokenSource::Effect,
        cannot_power_spells: false,
    });
    state.players[0].crystals.green = 1;
    state.source.dice.push(SourceDie {
        id: SourceDieId::from("die_green"),
        color: ManaColor::Green,
        is_depleted: false,
        taken_by_player_id: None,
    });
    state.players[0].hand = vec![CardId::from(CARD_MARCH), CardId::from(CARD_MARCH)];

    // Invoke March -> Immediate Green (appended after the older normal Green token).
    apply(
        &mut state,
        &mut undo,
        0,
        &LegalAction::UseSkill {
            skill_id: SkillId::from(SKILL_ARYTHEA_INVOCATION),
        },
    );
    assert_eq!(state.players[0].pure_mana.len(), 2);
    assert_eq!(state.players[0].pure_mana[0].source, ManaTokenSource::Effect);
    assert_eq!(state.players[0].pure_mana[1].source, ManaTokenSource::Immediate);

    // Powering March must NOT offer Crystal or Die via ManaSourceSelect; it auto-pays with Token,
    // removing the Immediate token and preserving the older normal Green token!
    apply(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardPowered {
            hand_index: 0,
            card_id: CardId::from(CARD_MARCH),
            mana_color: Some(BasicManaColor::Green),
        },
    );
    assert!(
        !state.players[0].pending.has_active(),
        "crystal/die bypass options must be filtered out of ManaSourceSelect"
    );
    assert_eq!(state.players[0].move_points, 4);
    assert_eq!(state.players[0].crystals.green, 1);
    assert_eq!(state.players[0].pure_mana.len(), 1);
    assert_eq!(
        state.players[0].pure_mana[0].source,
        ManaTokenSource::Effect,
        "pre-existing normal Green token must be preserved when Immediate token is spent"
    );
}

#[test]
fn day_black_gating_dungeon_night_rules_and_polarization_anti_laundering() {
    // 1. Day outdoors without Polarization: Wound + Fireball in Attack phase offers ONLY Red.
    let (mut state, mut undo) = solo_invocation_state(TimeOfDay::Day);
    enter_simple_combat(&mut state, CombatPhase::Attack, false);
    state.players[0].crystals.red = 1;
    state.players[0].hand = vec![CardId::from(CARD_WOUND), CardId::from(CARD_FIREBALL)];
    apply(
        &mut state,
        &mut undo,
        0,
        &LegalAction::UseSkill {
            skill_id: SkillId::from(SKILL_ARYTHEA_INVOCATION),
        },
    );
    // Only (Wound, Red) is spendable (Fireball is basic/powered Red, Black illegal by Day).
    assert!(!state.players[0].pending.has_active());
    assert_eq!(state.players[0].pure_mana[0].color, ManaColor::Red);

    // 2. Day in Dungeon (night_mana_rules = true): Wound + Fireball + Red crystal offers BOTH Red & Black.
    let (mut state, mut undo) = solo_invocation_state(TimeOfDay::Day);
    enter_simple_combat(&mut state, CombatPhase::Attack, true);
    state.players[0].crystals.red = 1;
    state.players[0].hand = vec![CardId::from(CARD_WOUND), CardId::from(CARD_FIREBALL)];
    apply(
        &mut state,
        &mut undo,
        0,
        &LegalAction::UseSkill {
            skill_id: SkillId::from(SKILL_ARYTHEA_INVOCATION),
        },
    );
    let Some(ActivePending::Choice(ref choice)) = state.players[0].pending.active else {
        panic!("expected InvocationDiscard choice with Red and Black in Dungeon");
    };
    let ChoiceResolution::InvocationDiscard { ref options } = choice.resolution else {
        panic!("expected InvocationDiscard resolution");
    };
    assert!(options.iter().any(|o| o.is_wound && o.mana_color == ManaColor::Black));
    let black_idx = options
        .iter()
        .position(|o| o.is_wound && o.mana_color == ManaColor::Black)
        .unwrap();
    apply(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ResolveChoice {
            choice_index: black_idx,
        },
    );
    assert_eq!(state.players[0].pure_mana[0].color, ManaColor::Black);
    apply(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardPowered {
            hand_index: 0,
            card_id: CardId::from(CARD_FIREBALL),
            mana_color: None,
        },
    );
    assert!(!state.players[0].has_immediate_spend_mana());

    // 3. Day outdoors WITH Polarization, lone Wound, NO consumer -> Invocation NOT enumerated (no laundering!).
    let (mut state, _) = solo_invocation_state(TimeOfDay::Day);
    state.players[0]
        .skills
        .push(SkillId::from(SKILL_ARYTHEA_POLARIZATION));
    state.players[0].hand = vec![CardId::from(CARD_WOUND)];
    assert!(
        !enumerate_legal_actions(&state, 0).actions.iter().any(|a| matches!(
            a,
            LegalAction::UseSkill { skill_id } if skill_id.as_str() == SKILL_ARYTHEA_INVOCATION
        )),
        "Polarization must not allow laundering Day Black mana into an unspendable token"
    );

    // 4. Day outdoors WITH Polarization + [Wound, March]: Wound -> Black -> Polarization -> Green
    //    (cannot_power_spells: true, Immediate preserved) -> must power March (cannot EndTurn).
    let (mut state, mut undo) = solo_invocation_state(TimeOfDay::Day);
    state.players[0]
        .skills
        .push(SkillId::from(SKILL_ARYTHEA_POLARIZATION));
    state.players[0].hand = vec![CardId::from(CARD_WOUND), CardId::from(CARD_MARCH)];
    apply(
        &mut state,
        &mut undo,
        0,
        &LegalAction::UseSkill {
            skill_id: SkillId::from(SKILL_ARYTHEA_INVOCATION),
        },
    );
    // Only (Wound, Black) leads to a spend (via Polarization -> Green -> March).
    assert!(!state.players[0].pending.has_active());
    assert_eq!(state.players[0].pure_mana[0].color, ManaColor::Black);
    assert_eq!(state.players[0].pure_mana[0].source, ManaTokenSource::Immediate);

    // Polarization auto-converts Black -> Green (only Green has a spend: March), keeping Immediate + cannot_power_spells.
    apply(
        &mut state,
        &mut undo,
        0,
        &LegalAction::UseSkill {
            skill_id: SkillId::from(SKILL_ARYTHEA_POLARIZATION),
        },
    );
    assert!(!state.players[0].pending.has_active());
    assert_eq!(state.players[0].pure_mana.len(), 1);
    assert_eq!(state.players[0].pure_mana[0].color, ManaColor::Green);
    assert_eq!(state.players[0].pure_mana[0].source, ManaTokenSource::Immediate);
    assert!(state.players[0].pure_mana[0].cannot_power_spells);
    // Still locked in immediate-spend mode: EndTurn rejected.
    let epoch = state.action_epoch;
    assert!(apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndTurn, epoch).is_err());

    // Power March consumes the polarized Immediate Green token.
    apply(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardPowered {
            hand_index: 0,
            card_id: CardId::from(CARD_MARCH),
            mana_color: Some(BasicManaColor::Green),
        },
    );
    assert!(!state.players[0].has_immediate_spend_mana());
    assert_eq!(state.players[0].move_points, 4);
}

#[test]
fn empty_deck_last_card_mage_tower_buy_spell_does_not_force_forfeit() {
    let (mut state, mut undo) = solo_invocation_state(TimeOfDay::Day);
    state.players[0].deck.clear();
    state.players[0].hand = vec![CardId::from(CARD_MARCH)];
    let pos = state.players[0].position.unwrap();
    state.map.hexes.get_mut(&pos.key()).unwrap().site = Some(Site {
        site_type: SiteType::MageTower,
        owner: Some(state.players[0].id.clone()),
        is_conquered: true,
        is_burned: false,
        city_color: None,
        mine_color: None,
        deep_mine_colors: None,
        is_secret: false,
    });
    state.players[0].flags.insert(PlayerFlags::IS_INTERACTING);
    state.players[0].influence_points = 7;
    state.offers.units.clear();
    state.offers.spells = vec![CardId::from(CARD_RESTORATION)]; // Green spell

    apply(
        &mut state,
        &mut undo,
        0,
        &LegalAction::UseSkill {
            skill_id: SkillId::from(SKILL_ARYTHEA_INVOCATION),
        },
    );
    assert!(state.players[0].hand.is_empty());
    assert!(state.players[0].deck.is_empty());
    assert!(state.players[0].has_immediate_spend_mana());

    let actions = enumerate_legal_actions(&state, 0).actions;
    assert_eq!(
        actions,
        vec![LegalAction::BuySpell {
            card_id: CardId::from(CARD_RESTORATION),
            offer_index: 0,
            mana_color: BasicManaColor::Green,
        }],
        "empty deck + empty hand must offer BuySpell instead of ForfeitTurn while holding Immediate mana"
    );
    apply(&mut state, &mut undo, 0, &actions[0]);
    assert!(!state.players[0].has_immediate_spend_mana());
}

#[test]
fn diverse_mana_consumers_post_payment_compound_units_skills_sites_and_seals() {
    // 1. Pure Magic powered: Blue crystal pays primary cost, Red Immediate pays PureMagic in combat.
    let (mut state, mut undo) = solo_invocation_state(TimeOfDay::Day);
    enter_simple_combat(&mut state, CombatPhase::Attack, false);
    state.players[0].crystals.blue = 1;
    state.players[0].crystals.green = 1; // must not bypass Red Immediate
    state.players[0].hand = vec![CardId::from(CARD_WOUND), CardId::from(CARD_PURE_MAGIC)];
    apply(
        &mut state,
        &mut undo,
        0,
        &LegalAction::UseSkill {
            skill_id: SkillId::from(SKILL_ARYTHEA_INVOCATION),
        },
    );
    // Pick Wound -> Red if multiple options (PureMagic itself can also be discarded for Green/White, wait:
    // discarding PureMagic leaves only Wound with no consumer, so ONLY Wound -> Red is valid!).
    assert!(!state.players[0].pending.has_active());
    assert_eq!(state.players[0].pure_mana[0].color, ManaColor::Red);
    apply(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardPowered {
            hand_index: 0,
            card_id: CardId::from(CARD_PURE_MAGIC),
            mana_color: Some(BasicManaColor::Blue),
        },
    );
    assert!(!state.players[0].has_immediate_spend_mana());
    assert_eq!(state.players[0].combat_accumulator.attack.normal, 7);

    // 2. Mana Bolt basic: Blue crystal pays spell cast, Red Immediate pays ColdFire attack in combat.
    let (mut state, mut undo) = solo_invocation_state(TimeOfDay::Day);
    enter_simple_combat(&mut state, CombatPhase::Attack, false);
    state.players[0].crystals.blue = 1;
    state.players[0].crystals.white = 1;
    state.players[0].hand = vec![CardId::from(CARD_WOUND), CardId::from(CARD_MANA_BOLT)];
    apply(
        &mut state,
        &mut undo,
        0,
        &LegalAction::UseSkill {
            skill_id: SkillId::from(SKILL_ARYTHEA_INVOCATION),
        },
    );
    assert!(!state.players[0].pending.has_active());
    assert_eq!(state.players[0].pure_mana[0].color, ManaColor::Red);
    apply(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_MANA_BOLT),
        },
    );
    assert!(!state.players[0].has_immediate_spend_mana());
    assert_eq!(state.players[0].combat_accumulator.attack.normal_elements.cold_fire, 7);

    // 3. Goldyx Crystal Joy basic (Compound containing ConvertManaToCrystal).
    let (mut state, mut undo) = solo_invocation_state(TimeOfDay::Day);
    state.players[0].hand = vec![CardId::from(CARD_WOUND), CardId::from(CARD_GOLDYX_CRYSTAL_JOY)];
    apply(
        &mut state,
        &mut undo,
        0,
        &LegalAction::UseSkill {
            skill_id: SkillId::from(SKILL_ARYTHEA_INVOCATION),
        },
    );
    assert!(!state.players[0].pending.has_active());
    assert_eq!(state.players[0].pure_mana[0].color, ManaColor::Red);
    apply(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_GOLDYX_CRYSTAL_JOY),
        },
    );
    assert!(!state.players[0].has_immediate_spend_mana());
    assert_eq!(state.players[0].crystals.red, 1);

    // 4. Altem Mages ColdFire omits Free tier when holding Immediate Red.
    let (mut state, mut undo) = solo_invocation_state(TimeOfDay::Day);
    enter_simple_combat(&mut state, CombatPhase::Attack, false);
    state.players[0].hand = vec![CardId::from(CARD_WOUND)];
    state.players[0].units.push(PlayerUnit {
        instance_id: UnitInstanceId::from("altem_0"),
        unit_id: UnitId::from(UNIT_ALTEM_MAGES),
        level: 4,
        state: UnitState::Ready,
        wounded: false,
        poisoned: false,
        used_resistance_this_combat: false,
        used_ability_indices: Vec::new(),
        mana_token: None,
    });
    apply(
        &mut state,
        &mut undo,
        0,
        &LegalAction::UseSkill {
            skill_id: SkillId::from(SKILL_ARYTHEA_INVOCATION),
        },
    );
    // Altem Mages ability 0 (GainManaChoose) must be rejected; ability 1 (AltemMagesColdFire) allowed.
    let epoch = state.action_epoch;
    assert!(apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ActivateUnit {
            unit_instance_id: UnitInstanceId::from("altem_0"),
            ability_index: 0,
        },
        epoch,
    )
    .is_err());
    apply(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ActivateUnit {
            unit_instance_id: UnitInstanceId::from("altem_0"),
            ability_index: 1,
        },
    );
    let Some(ActivePending::UnitAbilityChoice { ref options, .. }) =
        state.players[0].pending.active
    else {
        panic!("expected UnitAbilityChoice for Altem Mages ColdFire");
    };
    assert!(
        options.iter().all(|o| !matches!(
            o,
            mk_types::pending::UnitAbilityChoiceOption::GainColdFireAttack {
                mana_cost: mk_types::pending::AltemMagesManaScaling::Free,
                ..
            } | mk_types::pending::UnitAbilityChoiceOption::GainColdFireBlock {
                mana_cost: mk_types::pending::AltemMagesManaScaling::Free,
                ..
            }
        )),
        "Free scaling must be omitted during Immediate spend: {options:?}"
    );
    let choice_actions = enumerate_legal_actions(&state, 0).actions;
    apply(&mut state, &mut undo, 0, &choice_actions[0]);
    assert!(!state.players[0].has_immediate_spend_mana());
    assert_eq!(
        state.players[0].combat_accumulator.attack.normal_elements.cold_fire, 7,
        "Altem Mages ColdFire with Red Immediate mana must grant ColdFire Attack 7"
    );

    // 5. FlipSkillBack(Arcane Disguise) spends Immediate Green.
    let (mut state, mut undo) = solo_invocation_state(TimeOfDay::Day);
    state.players[0]
        .skills
        .push(SkillId::from(SKILL_KRANG_ARCANE_DISGUISE));
    state.players[0]
        .skill_flip_state
        .flipped_skills
        .push(SkillId::from(SKILL_KRANG_ARCANE_DISGUISE));
    state.players[0].hand = vec![CardId::from(CARD_MARCH)];
    apply(
        &mut state,
        &mut undo,
        0,
        &LegalAction::UseSkill {
            skill_id: SkillId::from(SKILL_ARYTHEA_INVOCATION),
        },
    );
    assert_eq!(state.players[0].pure_mana[0].color, ManaColor::Green);
    apply(
        &mut state,
        &mut undo,
        0,
        &LegalAction::FlipSkillBack {
            skill_id: SkillId::from(SKILL_KRANG_ARCANE_DISGUISE),
        },
    );
    assert!(!state.players[0].has_immediate_spend_mana());
    assert!(state.players[0].skill_flip_state.flipped_skills.is_empty());

    // 6. AltarTribute spends Immediate Red + 2 Red crystals.
    let (mut state, mut undo) = solo_invocation_state(TimeOfDay::Day);
    let pos = state.players[0].position.unwrap();
    let hex = state.map.hexes.get_mut(&pos.key()).unwrap();
    hex.site = Some(Site {
        site_type: SiteType::AncientRuins,
        owner: None,
        is_conquered: false,
        is_burned: false,
        city_color: None,
        mine_color: None,
        deep_mine_colors: None,
        is_secret: false,
    });
    hex.ruins_token = Some(RuinsToken {
        token_id: RuinsTokenId::from(RUINS_ALTAR_RED),
        is_revealed: true,
    });
    state.players[0].crystals.red = 2;
    state.players[0].hand = vec![CardId::from(CARD_WOUND)];
    apply(
        &mut state,
        &mut undo,
        0,
        &LegalAction::UseSkill {
            skill_id: SkillId::from(SKILL_ARYTHEA_INVOCATION),
        },
    );
    let altar_action = enumerate_legal_actions(&state, 0)
        .actions
        .into_iter()
        .find(|a| matches!(a, LegalAction::AltarTribute { .. }))
        .expect("AltarTribute should be offered using Immediate Red");
    apply(&mut state, &mut undo, 0, &altar_action);
    assert!(!state.players[0].has_immediate_spend_mana());

    // 7. RemoveMagicalSeal spends Immediate Red.
    let (mut state, mut undo) = solo_invocation_state(TimeOfDay::Day);
    state.scenario_config.variants = CompetitiveVariantsConfig {
        magical_seals: Some(MagicalSealsVariant::Mild),
        ..Default::default()
    };
    state.magical_seals = vec![MagicalSeal {
        row: 1,
        threshold: 3,
        color: ManaColor::Red,
    }];
    state.players[0].hand = vec![CardId::from(CARD_WOUND)];
    apply(
        &mut state,
        &mut undo,
        0,
        &LegalAction::UseSkill {
            skill_id: SkillId::from(SKILL_ARYTHEA_INVOCATION),
        },
    );
    apply(
        &mut state,
        &mut undo,
        0,
        &LegalAction::RemoveMagicalSeal {
            row: 1,
            mana_color: ManaColor::Red,
        },
    );
    assert!(!state.players[0].has_immediate_spend_mana());
    assert!(state.magical_seals.is_empty());

    // 8. Secret Ways auto-pays Lake with Immediate Blue (via Polarization Red -> Blue) with no decline choice.
    let (mut state, mut undo) = solo_invocation_state(TimeOfDay::Day);
    state.players[0]
        .skills
        .push(SkillId::from(SKILL_ARYTHEA_POLARIZATION));
    state.players[0]
        .skills
        .push(SkillId::from(SKILL_BRAEVALAR_SECRET_WAYS));
    state.players[0].hand = vec![CardId::from(CARD_WOUND)];
    apply(
        &mut state,
        &mut undo,
        0,
        &LegalAction::UseSkill {
            skill_id: SkillId::from(SKILL_ARYTHEA_INVOCATION),
        },
    );
    // Both Wound -> Red and Wound -> Black polarize to Blue for Secret Ways; pick Red (index 0).
    assert!(
        state.players[0].pending.has_active(),
        "both Red and Black should be offered when both polarize to Blue for Secret Ways"
    );
    apply(&mut state, &mut undo, 0, &LegalAction::ResolveChoice { choice_index: 0 });
    apply(
        &mut state,
        &mut undo,
        0,
        &LegalAction::UseSkill {
            skill_id: SkillId::from(SKILL_ARYTHEA_POLARIZATION),
        },
    );
    assert_eq!(state.players[0].pure_mana[0].color, ManaColor::Blue);
    assert_eq!(state.players[0].pure_mana[0].source, ManaTokenSource::Immediate);
    apply(
        &mut state,
        &mut undo,
        0,
        &LegalAction::UseSkill {
            skill_id: SkillId::from(SKILL_BRAEVALAR_SECRET_WAYS),
        },
    );
    assert!(
        !state.players[0].pending.has_active(),
        "Secret Ways must auto-pay Immediate Blue for Lake with no decline option"
    );
    assert!(!state.players[0].has_immediate_spend_mana());
    assert_eq!(state.players[0].move_points, 1);

    // 9. Blood of Ancients basic restricts BloodBasicManaSelect to Immediate Token (no Crystal bypass).
    let (mut state, mut undo) = solo_invocation_state(TimeOfDay::Day);
    state.players[0].crystals.red = 1;
    state.players[0].crystals.green = 1;
    state.offers.advanced_actions = vec![CardId::from(CARD_BLOOD_RAGE), CardId::from(CARD_PURE_MAGIC)];
    state.players[0].hand = vec![CardId::from(CARD_WOUND), CardId::from(CARD_BLOOD_OF_ANCIENTS)];
    apply(
        &mut state,
        &mut undo,
        0,
        &LegalAction::UseSkill {
            skill_id: SkillId::from(SKILL_ARYTHEA_INVOCATION),
        },
    );
    assert_eq!(state.players[0].pure_mana[0].color, ManaColor::Red);
    apply(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_BLOOD_OF_ANCIENTS),
        },
    );
    assert!(!state.players[0].has_immediate_spend_mana());
    assert_eq!(state.players[0].crystals.red, 1);
    assert_eq!(state.players[0].crystals.green, 1);

    // 10. Krang Regenerate restricts RegenerateMana to Immediate token (no crystal/die bypass).
    let (mut state, mut undo) = solo_invocation_state(TimeOfDay::Day);
    state.players[0]
        .skills
        .push(SkillId::from(SKILL_KRANG_REGENERATE));
    state.players[0].crystals.blue = 1;
    state.players[0].hand = vec![CardId::from(CARD_WOUND), CardId::from(CARD_WOUND)];
    apply(
        &mut state,
        &mut undo,
        0,
        &LegalAction::UseSkill {
            skill_id: SkillId::from(SKILL_ARYTHEA_INVOCATION),
        },
    );
    assert_eq!(state.players[0].pure_mana[0].color, ManaColor::Red);
    apply(
        &mut state,
        &mut undo,
        0,
        &LegalAction::UseSkill {
            skill_id: SkillId::from(SKILL_KRANG_REGENERATE),
        },
    );
    assert!(!state.players[0].pending.has_active());
    assert!(!state.players[0].has_immediate_spend_mana());
    assert_eq!(state.players[0].crystals.blue, 1);
}

#[test]
fn empty_undo_stack_randomized_parity_never_deadlocks_after_invocation() {
    let card_pool = [
        CARD_WOUND,
        CARD_MARCH,
        CARD_SWIFTNESS,
        CARD_RAGE,
        CARD_STAMINA,
        CARD_CRYSTALLIZE,
        CARD_GOLDYX_CRYSTAL_JOY,
        CARD_PURE_MAGIC,
        CARD_FIREBALL,
        CARD_MANA_BOLT,
        CARD_BLOOD_OF_ANCIENTS,
        CARD_SONG_OF_WIND,
    ];
    let mut rng = RngState::new(1481);
    let mut exercised_seeds = 0usize;

    for seed in 0..80u32 {
        let time = if seed % 2 == 0 {
            TimeOfDay::Day
        } else {
            TimeOfDay::Night
        };
        let (mut state, _) = solo_invocation_state(time);
        if seed % 3 == 0 {
            state.players[0]
                .skills
                .push(SkillId::from(SKILL_ARYTHEA_POLARIZATION));
        }
        if seed % 4 == 0 {
            let phase = match (seed / 4) % 3 {
                0 => CombatPhase::RangedSiege,
                1 => CombatPhase::Block,
                _ => CombatPhase::Attack,
            };
            enter_simple_combat(&mut state, phase, seed % 8 == 0);
        } else if seed % 5 == 0 {
            let pos = state.players[0].position.unwrap();
            state.map.hexes.get_mut(&pos.key()).unwrap().site = Some(Site {
                site_type: SiteType::MageTower,
                owner: Some(state.players[0].id.clone()),
                is_conquered: true,
                is_burned: false,
                city_color: None,
                mine_color: None,
                deep_mine_colors: None,
                is_secret: false,
            });
            state.players[0].flags.insert(PlayerFlags::IS_INTERACTING);
            state.players[0].influence_points = 7;
            state.offers.spells = vec![CardId::from(CARD_EXPOSE), CardId::from(CARD_RESTORATION)];
        }
        state.offers.advanced_actions = vec![CardId::from(CARD_BLOOD_RAGE)];
        state.players[0].crystals.blue = u8::from(seed % 2 == 0);
        state.players[0].crystals.red = u8::from(seed % 3 == 1);
        state.players[0].crystals.white = u8::from(seed % 4 == 1);
        if seed % 6 == 0 {
            state.players[0].pure_mana.push(ManaToken {
                color: ManaColor::Gold,
                source: ManaTokenSource::Effect,
                cannot_power_spells: false,
            });
        }

        let hand_len = 1 + (rng.next_int(0, 4) as usize);
        for _ in 0..hand_len {
            let idx = rng.next_int(0, (card_pool.len() - 1) as u32) as usize;
            state.players[0].hand.push(CardId::from(card_pool[idx]));
        }

        let inv_action = LegalAction::UseSkill {
            skill_id: SkillId::from(SKILL_ARYTHEA_INVOCATION),
        };
        if !enumerate_legal_actions(&state, 0).actions.contains(&inv_action) {
            continue;
        }
        exercised_seeds += 1;

        // Activate Invocation and explore EVERY enumerated InvocationOption without UndoStack.
        let mut after_use = state.clone();
        let mut no_undo = UndoStack::new();
        apply(&mut after_use, &mut no_undo, 0, &inv_action);

        let post_invocation_states: Vec<GameState> = if after_use.players[0].pending.has_active() {
            let choice_actions = enumerate_legal_actions(&after_use, 0).actions;
            assert!(!choice_actions.is_empty(), "seed {seed}: choice must have options");
            choice_actions
                .into_iter()
                .map(|choice| {
                    let mut branch = after_use.clone();
                    let mut u = UndoStack::new();
                    apply(&mut branch, &mut u, 0, &choice);
                    branch
                })
                .collect()
        } else {
            vec![after_use]
        };

        for post in post_invocation_states {
            assert!(
                post.players[0].has_immediate_spend_mana(),
                "seed {seed}: Invocation must yield Immediate token"
            );
            let spend_actions = enumerate_legal_actions(&post, 0).actions;
            assert!(
                !spend_actions.is_empty(),
                "seed {seed}: empty UndoStack must NEVER deadlock after Invocation"
            );
            for action in spend_actions {
                let mut exec = post.clone();
                let mut u = UndoStack::new();
                apply(&mut exec, &mut u, 0, &action);
                // Resolve any follow-up pending choices (e.g. Polarization, ManaSourceSelect, PureMagicConsume).
                let mut steps = 0;
                while exec.players[0].pending.has_active() {
                    let next = enumerate_legal_actions(&exec, 0).actions;
                    assert!(
                        !next.is_empty(),
                        "seed {seed}: follow-up pending after {action:?} must not deadlock"
                    );
                    apply(&mut exec, &mut u, 0, &next[0]);
                    steps += 1;
                    assert!(steps <= 6, "seed {seed}: unexpected pending loop after {action:?}");
                }
                if matches!(
                    action,
                    LegalAction::UseSkill { ref skill_id } if skill_id.as_str() == SKILL_ARYTHEA_POLARIZATION
                ) {
                    // Polarization preserves Immediate and must lead to a real non-Polarization spend.
                    assert!(exec.players[0].has_immediate_spend_mana());
                    let after_pol = enumerate_legal_actions(&exec, 0).actions;
                    assert!(
                        !after_pol.is_empty(),
                        "seed {seed}: polarized Immediate token must have a real spend"
                    );
                    apply(&mut exec, &mut u, 0, &after_pol[0]);
                    while exec.players[0].pending.has_active() {
                        let next = enumerate_legal_actions(&exec, 0).actions;
                        assert!(!next.is_empty());
                        apply(&mut exec, &mut u, 0, &next[0]);
                    }
                }
                assert!(
                    !exec.players[0].has_immediate_spend_mana(),
                    "seed {seed}: Immediate token must be consumed after {action:?}"
                );
            }
        }
    }
    assert!(
        exercised_seeds >= 30,
        "expected >= 30 randomized Invocation seeds exercised, got {exercised_seeds}"
    );
}

#[test]
fn seal_graveyard_only_accepts_immediate_token_during_immediate_spend() {
    let (mut state, mut undo) = solo_invocation_state(TimeOfDay::Day);
    let pos = state.players[0].position.unwrap();
    state.map.liberation_sites.insert(
        pos.key(),
        LiberationSite {
            coord: pos,
            site_type: SiteType::Graveyard,
            is_liberated: true,
            liberated_by: Some(state.players[0].id.clone()),
            pending_spawns: Vec::new(),
            reward: None,
            reputation_bonus: 0,
            shield_on_liberate: false,
            requires_sealing: true,
            sealed_by: None,
        },
    );
    state.players[0].crystals.blue = 1;
    state.players[0].hand = vec![CardId::from(CARD_WOUND)];
    // Graveyard hex gives Night mana rules, so both Red and Black are allowed!
    state.map.hexes.get_mut(&pos.key()).unwrap().site = Some(Site {
        site_type: SiteType::Graveyard,
        owner: None,
        is_conquered: true,
        is_burned: false,
        city_color: None,
        mine_color: None,
        deep_mine_colors: None,
        is_secret: false,
    });

    apply(
        &mut state,
        &mut undo,
        0,
        &LegalAction::UseSkill {
            skill_id: SkillId::from(SKILL_ARYTHEA_INVOCATION),
        },
    );
    apply(&mut state, &mut undo, 0, &LegalAction::ResolveChoice { choice_index: 1 }); // Black
    assert_eq!(state.players[0].pure_mana[0].color, ManaColor::Black);

    let actions = enumerate_legal_actions(&state, 0).actions;
    assert_eq!(
        actions,
        vec![LegalAction::SealGraveyard {
            mana_source: ManaSourceInfo {
                source_type: ManaSourceType::Token,
                color: ManaColor::Black,
                die_id: None,
            },
        }],
        "SealGraveyard must offer only the Immediate Black token (not Blue crystal)"
    );
    apply(&mut state, &mut undo, 0, &actions[0]);
    assert!(!state.players[0].has_immediate_spend_mana());
    assert_eq!(state.players[0].crystals.blue, 1);
}

#[test]
fn circlet_borrowed_invocation_runs_two_sequential_uses_undo_expiry_and_mysterious_box() {
    // 1. Non-Arythea hero (Tovak) borrows Invocation from common_skills via Circlet (basic):
    //    Use #1 runs immediately, Use #2 is granted as BorrowedInvocationCharge and usable via UseSkill.
    let mut state = create_solo_game(42, Hero::Tovak);
    place_initial_tiles(&mut state);
    state.round_phase = RoundPhase::PlayerTurns;
    state.time_of_day = TimeOfDay::Day;
    state.source.dice.clear();
    state.offers.common_skills = vec![SkillId::from(SKILL_ARYTHEA_INVOCATION)];
    state.players[0].hand = vec![
        CardId::from(CARD_CIRCLET_OF_PROFICIENCY),
        CardId::from(CARD_MARCH),
        CardId::from(CARD_STAMINA),
        CardId::from(CARD_MARCH),
        CardId::from(CARD_RAGE),
    ];
    let mut undo = UndoStack::new();

    // Play Circlet basic -> select Invocation from common_skills (index 0).
    apply(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_CIRCLET_OF_PROFICIENCY),
        },
    );
    apply(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ResolveCircletOfProficiency { selection_index: 0 },
    );

    // 1st Invocation choice: pick an option that discards Stamina/Rage for Green to power March.
    let Some(ActivePending::Choice(ref choice)) = state.players[0].pending.active else {
        panic!("expected InvocationDiscard pending on 1st Circlet use");
    };
    let ChoiceResolution::InvocationDiscard { ref options } = choice.resolution else {
        panic!("expected InvocationDiscard resolution");
    };
    let stamina_green_idx = options
        .iter()
        .position(|o| o.card_id.as_str() == CARD_STAMINA && o.mana_color == ManaColor::Green)
        .expect("Stamina -> Green must be offered");
    apply(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ResolveChoice {
            choice_index: stamina_green_idx,
        },
    );
    assert!(state.players[0].has_immediate_spend_mana());
    // While holding Immediate Green, UseSkill(Invocation) must NOT be offered (1-token invariant).
    assert!(
        !enumerate_legal_actions(&state, 0).actions.iter().any(|a| matches!(
            a,
            LegalAction::UseSkill { skill_id } if skill_id.as_str() == SKILL_ARYTHEA_INVOCATION
        )),
        "2nd borrowed Invocation charge must stay hidden until 1st Immediate token is spent"
    );

    // Undo reverts cleanly to InvocationDiscard, and another Undo reverts before ResolveCircletOfProficiency.
    apply(&mut state, &mut undo, 0, &LegalAction::Undo);
    assert!(!state.players[0].has_immediate_spend_mana());
    assert!(state.players[0].pending.has_active());
    apply(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ResolveChoice {
            choice_index: stamina_green_idx,
        },
    );

    // Spend Token #1 powering March.
    let march_idx = state.players[0]
        .hand
        .iter()
        .position(|c| c.as_str() == CARD_MARCH)
        .unwrap();
    apply(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardPowered {
            hand_index: march_idx,
            card_id: CardId::from(CARD_MARCH),
            mana_color: Some(BasicManaColor::Green),
        },
    );
    assert!(!state.players[0].has_immediate_spend_mana());
    assert_eq!(state.players[0].move_points, 4);

    // Now the 2nd borrowed Invocation charge is available via UseSkill even though Tovak doesn't own it!
    let inv_use = LegalAction::UseSkill {
        skill_id: SkillId::from(SKILL_ARYTHEA_INVOCATION),
    };
    assert!(
        enumerate_legal_actions(&state, 0).actions.contains(&inv_use),
        "borrowed 2nd Invocation charge must be enumerated for unowned hero"
    );
    apply(&mut state, &mut undo, 0, &inv_use);
    // Remaining hand: [March, Rage] -> ONLY (Rage, Green) can power March -> auto-executes!
    assert!(!state.players[0].pending.has_active());
    assert_eq!(state.players[0].pure_mana.len(), 1);
    assert_eq!(state.players[0].pure_mana[0].color, ManaColor::Green);
    assert_eq!(state.players[0].pure_mana[0].source, ManaTokenSource::Immediate);
    // Consumed borrowed charge, did NOT pollute used_this_turn.
    assert!(state.players[0].skill_cooldowns.used_this_turn.is_empty());

    // Spend Token #2 powering the second March.
    apply(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardPowered {
            hand_index: 0,
            card_id: CardId::from(CARD_MARCH),
            mana_color: Some(BasicManaColor::Green),
        },
    );
    assert!(!state.players[0].has_immediate_spend_mana());
    assert_eq!(state.players[0].move_points, 8);
    assert!(
        !enumerate_legal_actions(&state, 0).actions.contains(&inv_use),
        "no further Invocation charges should remain"
    );

    // 2. Unused 2nd borrowed charge expires cleanly at end of turn, and owned + Circlet gives 3 uses.
    let (mut state, mut undo) = solo_invocation_state(TimeOfDay::Day);
    state.players[0].hand = vec![
        CardId::from(CARD_CIRCLET_OF_PROFICIENCY),
        CardId::from(CARD_MARCH),
        CardId::from(CARD_MARCH),
    ];
    apply(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_CIRCLET_OF_PROFICIENCY),
        },
    );
    apply(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ResolveCircletOfProficiency { selection_index: 0 },
    );
    // Auto-executed (March -> Green); spend it on remaining March.
    apply(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardPowered {
            hand_index: 0,
            card_id: CardId::from(CARD_MARCH),
            mana_color: Some(BasicManaColor::Green),
        },
    );
    assert!(
        state.active_modifiers.iter().any(|m| matches!(
            m.effect,
            mk_types::modifier::ModifierEffect::BorrowedInvocationCharge
        )),
        "unused 2nd charge sits as Turn-duration modifier"
    );
    assert!(
        state.players[0].skill_cooldowns.used_this_turn.is_empty(),
        "Circlet borrowing must not mark owned Invocation used_this_turn"
    );
    apply(&mut state, &mut undo, 0, &LegalAction::EndTurn);
    assert!(
        !state.active_modifiers.iter().any(|m| matches!(
            m.effect,
            mk_types::modifier::ModifierEffect::BorrowedInvocationCharge
        )),
        "unused BorrowedInvocationCharge must expire at turn end"
    );

    // 3. Mysterious Box -> Circlet of Proficiency (basic) -> Invocation resumes +1 Fame continuation.
    let mut state = create_solo_game(42, Hero::Tovak);
    place_initial_tiles(&mut state);
    state.round_phase = RoundPhase::PlayerTurns;
    state.time_of_day = TimeOfDay::Day;
    state.source.dice.clear();
    state.offers.artifacts.clear();
    state.decks.artifact_deck = vec![CardId::from(CARD_CIRCLET_OF_PROFICIENCY)];
    state.decks.artifact_deck_initialized = true;
    state.offers.common_skills = vec![SkillId::from(SKILL_ARYTHEA_INVOCATION)];
    state.players[0].hand = vec![
        CardId::from(CARD_MYSTERIOUS_BOX),
        CardId::from(CARD_MARCH),
        CardId::from(CARD_MARCH),
    ];
    let mut undo = UndoStack::new();
    let fame_before = state.players[0].fame;
    apply(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_MYSTERIOUS_BOX),
        },
    );
    // Resolve Mysterious Box choice: index 0 = play revealed artifact basic (Circlet basic).
    apply(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ResolveChoice { choice_index: 0 },
    );
    // Select Invocation from Circlet.
    apply(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ResolveCircletOfProficiency { selection_index: 0 },
    );
    assert!(state.players[0].has_immediate_spend_mana());
    assert_eq!(
        state.players[0].fame,
        fame_before + 1,
        "Mysterious Box (basic) + Circlet + Invocation must resume and award +1 Fame continuation"
    );
    // Spend Immediate Green on remaining March.
    apply(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardPowered {
            hand_index: 0,
            card_id: CardId::from(CARD_MARCH),
            mana_color: Some(BasicManaColor::Green),
        },
    );
    assert!(!state.players[0].has_immediate_spend_mana());
    assert_eq!(state.players[0].fame, fame_before + 1);
}

#[test]
fn blood_of_ancients_basic_cannot_spend_gold_effect_token_instead_of_immediate_red() {
    let (mut state, mut undo) = solo_invocation_state(TimeOfDay::Day);
    state.players[0].pure_mana.push(ManaToken {
        color: ManaColor::Gold,
        source: ManaTokenSource::Effect,
        cannot_power_spells: false,
    });
    state.offers.advanced_actions = vec![CardId::from(CARD_BLOOD_RAGE)];
    state.players[0].hand = vec![CardId::from(CARD_WOUND), CardId::from(CARD_BLOOD_OF_ANCIENTS)];

    apply(
        &mut state,
        &mut undo,
        0,
        &LegalAction::UseSkill {
            skill_id: SkillId::from(SKILL_ARYTHEA_INVOCATION),
        },
    );
    assert!(state.players[0].has_immediate_spend_mana());
    assert_eq!(state.players[0].pure_mana.len(), 2);

    apply(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_BLOOD_OF_ANCIENTS),
        },
    );
    assert!(
        !state.players[0].pending.has_active(),
        "Blood of Ancients must not offer non-immediate Gold token as a BloodBasicManaSelect bypass"
    );
    assert!(
        !state.players[0].has_immediate_spend_mana(),
        "Immediate Red token must be consumed by Blood of Ancients"
    );
    assert_eq!(state.players[0].pure_mana.len(), 1);
    assert_eq!(state.players[0].pure_mana[0].color, ManaColor::Gold);
    assert_eq!(state.players[0].pure_mana[0].source, ManaTokenSource::Effect);
}

#[test]
fn direct_regenerate_without_wound_in_hand_is_rejected_during_immediate_spend() {
    let (mut state, mut undo) = solo_invocation_state(TimeOfDay::Day);
    state.players[0]
        .skills
        .push(SkillId::from(SKILL_KRANG_REGENERATE));
    // Single Wound + Pure Magic (with Red crystal? No, March isn't Red; use Rage so Wound -> Red has a real spend).
    enter_simple_combat(&mut state, CombatPhase::Attack, false);
    state.players[0].hand = vec![CardId::from(CARD_WOUND), CardId::from(CARD_RAGE)];

    apply(
        &mut state,
        &mut undo,
        0,
        &LegalAction::UseSkill {
            skill_id: SkillId::from(SKILL_ARYTHEA_INVOCATION),
        },
    );
    // Wound -> Red auto-executes (only spendable option: Rage powered), leaving 0 Wounds in hand.
    assert!(state.players[0].has_immediate_spend_mana());
    assert!(!state.players[0].hand.iter().any(|c| c.as_str() == CARD_WOUND));

    let regen = LegalAction::UseSkill {
        skill_id: SkillId::from(SKILL_KRANG_REGENERATE),
    };
    assert!(
        !enumerate_legal_actions(&state, 0).actions.contains(&regen),
        "Regenerate must not be enumerated with 0 Wounds in hand"
    );
    let epoch = state.action_epoch;
    let err = apply_legal_action(&mut state, &mut undo, 0, &regen, epoch);
    assert!(
        err.is_err(),
        "direct UseSkill(Regenerate) must fail when player has 0 Wounds in hand"
    );
    assert!(
        state.players[0].has_immediate_spend_mana(),
        "rejected Regenerate must not consume Immediate mana"
    );
    assert!(
        !state.players[0]
            .skill_cooldowns
            .used_this_turn
            .iter()
            .any(|s| s.as_str() == SKILL_KRANG_REGENERATE),
        "rejected Regenerate must not consume turn cooldown"
    );
}

#[test]
fn song_of_wind_powered_auto_pays_immediate_blue_for_lake_without_decline() {
    let (mut state, mut undo) = solo_invocation_state(TimeOfDay::Day);
    state.players[0]
        .skills
        .push(SkillId::from(SKILL_ARYTHEA_POLARIZATION));
    state.players[0].crystals.white = 1;
    state.players[0].hand = vec![CardId::from(CARD_WOUND), CardId::from(CARD_SONG_OF_WIND)];

    apply(
        &mut state,
        &mut undo,
        0,
        &LegalAction::UseSkill {
            skill_id: SkillId::from(SKILL_ARYTHEA_INVOCATION),
        },
    );
    // Wound -> Red or Black (both polarize to Blue for Song of Wind Lake; also Black polarizes to White for Song of Wind primary).
    let Some(ActivePending::Choice(ref choice)) = state.players[0].pending.active else {
        panic!("expected InvocationDiscard choice for Wound -> Red/Black");
    };
    let ChoiceResolution::InvocationDiscard { ref options } = choice.resolution else {
        panic!("expected InvocationDiscard resolution");
    };
    let red_idx = options
        .iter()
        .position(|o| o.is_wound && o.mana_color == ManaColor::Red)
        .expect("Wound -> Red must be valid via Polarization -> Blue -> Song of Wind Lake");
    apply(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ResolveChoice {
            choice_index: red_idx,
        },
    );
    // Polarize Red -> Blue(Immediate).
    apply(
        &mut state,
        &mut undo,
        0,
        &LegalAction::UseSkill {
            skill_id: SkillId::from(SKILL_ARYTHEA_POLARIZATION),
        },
    );
    assert_eq!(state.players[0].pure_mana[0].color, ManaColor::Blue);
    assert_eq!(state.players[0].pure_mana[0].source, ManaTokenSource::Immediate);

    // Power Song of Wind using White crystal; Immediate Blue must auto-pay Lake cost 0 with no decline prompt.
    let sow = LegalAction::PlayCardPowered {
        hand_index: 0,
        card_id: CardId::from(CARD_SONG_OF_WIND),
        mana_color: Some(BasicManaColor::White),
    };
    assert!(
        enumerate_legal_actions(&state, 0).actions.contains(&sow),
        "Song of Wind powered must be offered to consume Immediate Blue for Lake"
    );
    apply(&mut state, &mut undo, 0, &sow);
    assert!(
        !state.players[0].pending.has_active(),
        "Song of Wind powered must auto-pay Immediate Blue with no SongOfWindLake decline choice"
    );
    assert!(!state.players[0].has_immediate_spend_mana());
    assert_eq!(state.players[0].crystals.white, 0);
    assert_eq!(state.players[0].move_points, 2);
    assert!(
        state.active_modifiers.iter().any(|m| matches!(
            m.effect,
            mk_types::modifier::ModifierEffect::TerrainCost {
                terrain: mk_types::modifier::TerrainOrAll::Specific(mk_types::enums::Terrain::Lake),
                replace_cost: Some(0),
                ..
            }
        )),
        "Song of Wind powered must grant Lake cost 0 modifier when auto-paying Immediate Blue"
    );
}

#[test]
fn endless_mana_buy_spell_consumes_immediate_token_without_softlock() {
    let (mut state, mut undo) = solo_invocation_state(TimeOfDay::Day);
    let pos = state.players[0].position.unwrap();
    state.map.hexes.get_mut(&pos.key()).unwrap().site = Some(Site {
        site_type: SiteType::MageTower,
        owner: Some(state.players[0].id.clone()),
        is_conquered: true,
        is_burned: false,
        city_color: None,
        mine_color: None,
        deep_mine_colors: None,
        is_secret: false,
    });
    state.players[0].flags.insert(PlayerFlags::IS_INTERACTING);
    state.players[0].influence_points = 7;
    state.offers.units.clear();
    state.offers.spells = vec![CardId::from(CARD_RESTORATION)];
    state.players[0].hand = vec![CardId::from(CARD_EMERALD_RING), CardId::from(CARD_MARCH)];

    // Play Emerald Ring powered -> EndlessMana { Green, Black } for the turn.
    apply(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardPowered {
            hand_index: 0,
            card_id: CardId::from(CARD_EMERALD_RING),
            mana_color: None,
        },
    );
    // Activate Invocation discarding March -> Immediate Green (auto-executed: only BuySpell Green is legal).
    apply(
        &mut state,
        &mut undo,
        0,
        &LegalAction::UseSkill {
            skill_id: SkillId::from(SKILL_ARYTHEA_INVOCATION),
        },
    );
    assert_eq!(state.players[0].pure_mana.len(), 1);
    assert_eq!(state.players[0].pure_mana[0].color, ManaColor::Green);
    assert_eq!(state.players[0].pure_mana[0].source, ManaTokenSource::Immediate);

    let buy_spell = LegalAction::BuySpell {
        card_id: CardId::from(CARD_RESTORATION),
        offer_index: 0,
        mana_color: BasicManaColor::Green,
    };
    assert!(enumerate_legal_actions(&state, 0).actions.contains(&buy_spell));
    apply(&mut state, &mut undo, 0, &buy_spell);

    assert!(
        !state.players[0].has_immediate_spend_mana(),
        "BuySpell must consume the Immediate Green token ahead of EndlessMana"
    );
    assert!(state.players[0].pure_mana.is_empty());
    let post_actions = enumerate_legal_actions_with_undo(&state, 0, &undo).actions;
    assert!(
        post_actions.contains(&LegalAction::EndTurn),
        "player must not softlock after checkpointed BuySpell; got {post_actions:?}"
    );
}

#[test]
fn endless_mana_buy_spell_consumes_immediate_gold_token_without_softlock() {
    let (mut state, mut undo) = solo_invocation_state(TimeOfDay::Day);
    let pos = state.players[0].position.unwrap();
    state.map.hexes.get_mut(&pos.key()).unwrap().site = Some(Site {
        site_type: SiteType::MageTower,
        owner: Some(state.players[0].id.clone()),
        is_conquered: true,
        is_burned: false,
        city_color: None,
        mine_color: None,
        deep_mine_colors: None,
        is_secret: false,
    });
    state.players[0].flags.insert(PlayerFlags::IS_INTERACTING);
    state.players[0].influence_points = 7;
    state.offers.spells = vec![CardId::from(CARD_RESTORATION)];
    state.players[0].hand = vec![CardId::from(CARD_EMERALD_RING)];

    apply(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardPowered {
            hand_index: 0,
            card_id: CardId::from(CARD_EMERALD_RING),
            mana_color: None,
        },
    );
    state.players[0].pure_mana.push(ManaToken {
        color: ManaColor::Gold,
        source: ManaTokenSource::Immediate,
        cannot_power_spells: false,
    });

    let buy_spell = LegalAction::BuySpell {
        card_id: CardId::from(CARD_RESTORATION),
        offer_index: 0,
        mana_color: BasicManaColor::Green,
    };
    assert!(enumerate_legal_actions(&state, 0).actions.contains(&buy_spell));
    apply(&mut state, &mut undo, 0, &buy_spell);

    assert!(
        !state.players[0].has_immediate_spend_mana(),
        "BuySpell(Green) must consume Immediate(Gold) ahead of EndlessMana(Green)"
    );
    assert!(state.players[0].pure_mana.is_empty());
    let post_actions = enumerate_legal_actions_with_undo(&state, 0, &undo).actions;
    assert!(
        post_actions.contains(&LegalAction::EndTurn),
        "player must not softlock after BuySpell with Immediate(Gold); got {post_actions:?}"
    );
}

#[test]
fn endless_mana_altar_tribute_duplicate_color_consumes_immediate_and_falls_back_to_endless() {
    let (mut state, mut undo) = solo_invocation_state(TimeOfDay::Day);
    let pos = state.players[0].position.unwrap();
    let hex = state.map.hexes.get_mut(&pos.key()).unwrap();
    hex.site = Some(Site {
        site_type: SiteType::AncientRuins,
        owner: None,
        is_conquered: false,
        is_burned: false,
        city_color: None,
        mine_color: None,
        deep_mine_colors: None,
        is_secret: false,
    });
    hex.ruins_token = Some(RuinsToken {
        token_id: RuinsTokenId::from(RUINS_ALTAR_GREEN),
        is_revealed: true,
    });
    state.players[0].pure_mana.push(ManaToken {
        color: ManaColor::Green,
        source: ManaTokenSource::Effect,
        cannot_power_spells: false,
    });
    state.players[0].hand = vec![CardId::from(CARD_EMERALD_RING), CardId::from(CARD_MARCH)];

    apply(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardPowered {
            hand_index: 0,
            card_id: CardId::from(CARD_EMERALD_RING),
            mana_color: None,
        },
    );
    apply(
        &mut state,
        &mut undo,
        0,
        &LegalAction::UseSkill {
            skill_id: SkillId::from(SKILL_ARYTHEA_INVOCATION),
        },
    );
    let altar_action = enumerate_legal_actions(&state, 0)
        .actions
        .into_iter()
        .find(|a| matches!(a, LegalAction::AltarTribute { .. }))
        .expect("AltarTribute should be offered with Immediate Green + EndlessMana Green");
    apply(&mut state, &mut undo, 0, &altar_action);

    assert!(
        !state.players[0].has_immediate_spend_mana(),
        "AltarTribute must consume Immediate Green once and use EndlessMana Green for remaining duplicate slots"
    );
    assert_eq!(state.players[0].pure_mana.len(), 1);
    assert_eq!(state.players[0].pure_mana[0].color, ManaColor::Green);
    assert_eq!(state.players[0].pure_mana[0].source, ManaTokenSource::Effect);
    assert!(state.map.hexes.get(&pos.key()).unwrap().ruins_token.is_none());
    let post_actions = enumerate_legal_actions_with_undo(&state, 0, &undo).actions;
    assert!(
        post_actions.contains(&LegalAction::EndTurn),
        "player must not softlock after checkpointed AltarTribute; got {post_actions:?}"
    );
}

#[test]
fn endless_mana_other_consumers_always_consume_immediate_token() {
    // 1. Blood of Ancients basic (checkpointed offer replenishment).
    let (mut state, mut undo) = solo_invocation_state(TimeOfDay::Day);
    state.offers.advanced_actions = vec![CardId::from(CARD_BLOOD_RAGE)];
    state.players[0].hand = vec![
        CardId::from(CARD_RUBY_RING),
        CardId::from(CARD_WOUND),
        CardId::from(CARD_BLOOD_OF_ANCIENTS),
    ];
    apply(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardPowered {
            hand_index: 0,
            card_id: CardId::from(CARD_RUBY_RING),
            mana_color: None,
        },
    );
    apply(
        &mut state,
        &mut undo,
        0,
        &LegalAction::UseSkill {
            skill_id: SkillId::from(SKILL_ARYTHEA_INVOCATION),
        },
    );
    assert_eq!(state.players[0].pure_mana[0].color, ManaColor::Red);
    apply(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_BLOOD_OF_ANCIENTS),
        },
    );
    assert!(!state.players[0].pending.has_active());
    assert!(!state.players[0].has_immediate_spend_mana());
    assert!(state.players[0].pure_mana.is_empty());
    assert!(
        state.players[0]
            .discard
            .iter()
            .chain(state.players[0].hand.iter())
            .any(|c| c.as_str() == CARD_BLOOD_RAGE),
        "Blood of Ancients should gain the matching Red AA"
    );
    assert!(
        enumerate_legal_actions_with_undo(&state, 0, &undo)
            .actions
            .contains(&LegalAction::EndTurn),
        "player must not softlock after Blood of Ancients basic"
    );

    // 2. Magic Talent powered (checkpointed spell offer replenishment).
    let (mut state, mut undo) = solo_invocation_state(TimeOfDay::Day);
    state.players[0].crystals.blue = 1;
    state.offers.spells = vec![CardId::from(CARD_RESTORATION)];
    state.players[0].hand = vec![
        CardId::from(CARD_EMERALD_RING),
        CardId::from(CARD_MARCH),
        CardId::from(CARD_MAGIC_TALENT),
    ];
    apply(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardPowered {
            hand_index: 0,
            card_id: CardId::from(CARD_EMERALD_RING),
            mana_color: None,
        },
    );
    apply(
        &mut state,
        &mut undo,
        0,
        &LegalAction::UseSkill {
            skill_id: SkillId::from(SKILL_ARYTHEA_INVOCATION),
        },
    );
    let Some(ActivePending::Choice(ref choice)) = state.players[0].pending.active else {
        panic!("expected InvocationDiscard choice with March and Magic Talent in hand");
    };
    let ChoiceResolution::InvocationDiscard { ref options } = choice.resolution else {
        panic!("expected InvocationDiscard resolution");
    };
    let march_green_idx = options
        .iter()
        .position(|o| o.card_id.as_str() == CARD_MARCH && o.mana_color == ManaColor::Green)
        .expect("March -> Green must be offered to buy Restoration via Magic Talent powered");
    apply(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ResolveChoice {
            choice_index: march_green_idx,
        },
    );
    assert_eq!(state.players[0].pure_mana[0].color, ManaColor::Green);
    apply(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardPowered {
            hand_index: 0,
            card_id: CardId::from(CARD_MAGIC_TALENT),
            mana_color: Some(BasicManaColor::Blue),
        },
    );
    assert!(!state.players[0].pending.has_active());
    assert!(!state.players[0].has_immediate_spend_mana());
    assert!(state.players[0].pure_mana.is_empty());
    assert_eq!(state.players[0].crystals.blue, 0);
    assert!(
        state.players[0]
            .discard
            .iter()
            .chain(state.players[0].hand.iter())
            .any(|c| c.as_str() == CARD_RESTORATION),
        "Magic Talent powered should gain Restoration"
    );
    assert!(
        enumerate_legal_actions_with_undo(&state, 0, &undo)
            .actions
            .contains(&LegalAction::EndTurn),
        "player must not softlock after Magic Talent powered"
    );

    // 3. Crystallize basic.
    let (mut state, mut undo) = solo_invocation_state(TimeOfDay::Day);
    state.players[0].hand = vec![
        CardId::from(CARD_RUBY_RING),
        CardId::from(CARD_WOUND),
        CardId::from(CARD_CRYSTALLIZE),
    ];
    apply(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardPowered {
            hand_index: 0,
            card_id: CardId::from(CARD_RUBY_RING),
            mana_color: None,
        },
    );
    apply(
        &mut state,
        &mut undo,
        0,
        &LegalAction::UseSkill {
            skill_id: SkillId::from(SKILL_ARYTHEA_INVOCATION),
        },
    );
    assert_eq!(state.players[0].pure_mana[0].color, ManaColor::Red);
    apply(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_CRYSTALLIZE),
        },
    );
    assert!(!state.players[0].has_immediate_spend_mana());
    assert!(state.players[0].pure_mana.is_empty());
    assert_eq!(state.players[0].crystals.red, 1);
    assert!(enumerate_legal_actions_with_undo(&state, 0, &undo)
        .actions
        .contains(&LegalAction::EndTurn));

    // 4. ActivateUnit (Altem Mages ColdFire).
    let (mut state, mut undo) = solo_invocation_state(TimeOfDay::Day);
    enter_simple_combat(&mut state, CombatPhase::Attack, false);
    state.players[0].hand = vec![CardId::from(CARD_RUBY_RING), CardId::from(CARD_WOUND)];
    state.players[0].units.push(PlayerUnit {
        instance_id: UnitInstanceId::from("altem_0"),
        unit_id: UnitId::from(UNIT_ALTEM_MAGES),
        level: 4,
        state: UnitState::Ready,
        wounded: false,
        poisoned: false,
        used_resistance_this_combat: false,
        used_ability_indices: Vec::new(),
        mana_token: None,
    });
    apply(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardPowered {
            hand_index: 0,
            card_id: CardId::from(CARD_RUBY_RING),
            mana_color: None,
        },
    );
    apply(
        &mut state,
        &mut undo,
        0,
        &LegalAction::UseSkill {
            skill_id: SkillId::from(SKILL_ARYTHEA_INVOCATION),
        },
    );
    assert_eq!(state.players[0].pure_mana[0].color, ManaColor::Red);
    apply(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ActivateUnit {
            unit_instance_id: UnitInstanceId::from("altem_0"),
            ability_index: 1,
        },
    );
    let choice_actions = enumerate_legal_actions(&state, 0).actions;
    apply(&mut state, &mut undo, 0, &choice_actions[0]);
    assert!(!state.players[0].has_immediate_spend_mana());
    assert!(state.players[0].pure_mana.is_empty());
    assert_eq!(
        state.players[0].combat_accumulator.attack.normal_elements.cold_fire,
        7
    );

    // 5. RemoveMagicalSeal.
    let (mut state, mut undo) = solo_invocation_state(TimeOfDay::Day);
    state.scenario_config.variants = CompetitiveVariantsConfig {
        magical_seals: Some(MagicalSealsVariant::Mild),
        ..Default::default()
    };
    state.magical_seals = vec![MagicalSeal {
        row: 1,
        threshold: 3,
        color: ManaColor::Red,
    }];
    state.players[0].hand = vec![CardId::from(CARD_RUBY_RING), CardId::from(CARD_WOUND)];
    apply(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardPowered {
            hand_index: 0,
            card_id: CardId::from(CARD_RUBY_RING),
            mana_color: None,
        },
    );
    apply(
        &mut state,
        &mut undo,
        0,
        &LegalAction::UseSkill {
            skill_id: SkillId::from(SKILL_ARYTHEA_INVOCATION),
        },
    );
    apply(
        &mut state,
        &mut undo,
        0,
        &LegalAction::RemoveMagicalSeal {
            row: 1,
            mana_color: ManaColor::Red,
        },
    );
    assert!(!state.players[0].has_immediate_spend_mana());
    assert!(state.players[0].pure_mana.is_empty());
    assert!(state.magical_seals.is_empty());

    // 6. SealGraveyard (Emerald Ring covers Black, matching Graveyard night mana rules).
    let (mut state, mut undo) = solo_invocation_state(TimeOfDay::Day);
    let pos = state.players[0].position.unwrap();
    state.map.liberation_sites.insert(
        pos.key(),
        LiberationSite {
            coord: pos,
            site_type: SiteType::Graveyard,
            is_liberated: true,
            liberated_by: Some(state.players[0].id.clone()),
            pending_spawns: Vec::new(),
            reward: None,
            reputation_bonus: 0,
            shield_on_liberate: false,
            requires_sealing: true,
            sealed_by: None,
        },
    );
    state.map.hexes.get_mut(&pos.key()).unwrap().site = Some(Site {
        site_type: SiteType::Graveyard,
        owner: None,
        is_conquered: true,
        is_burned: false,
        city_color: None,
        mine_color: None,
        deep_mine_colors: None,
        is_secret: false,
    });
    state.players[0].hand = vec![CardId::from(CARD_EMERALD_RING), CardId::from(CARD_WOUND)];
    apply(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardPowered {
            hand_index: 0,
            card_id: CardId::from(CARD_EMERALD_RING),
            mana_color: None,
        },
    );
    apply(
        &mut state,
        &mut undo,
        0,
        &LegalAction::UseSkill {
            skill_id: SkillId::from(SKILL_ARYTHEA_INVOCATION),
        },
    );
    let Some(ActivePending::Choice(ref choice)) = state.players[0].pending.active else {
        panic!("expected InvocationDiscard choice for Wound at Graveyard");
    };
    let ChoiceResolution::InvocationDiscard { ref options } = choice.resolution else {
        panic!("expected InvocationDiscard resolution");
    };
    let black_idx = options
        .iter()
        .position(|o| o.mana_color == ManaColor::Black)
        .expect("Black option should be offered at Graveyard");
    apply(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ResolveChoice {
            choice_index: black_idx,
        },
    );
    assert_eq!(state.players[0].pure_mana[0].color, ManaColor::Black);
    let seal_graveyard = LegalAction::SealGraveyard {
        mana_source: ManaSourceInfo {
            source_type: ManaSourceType::Token,
            color: ManaColor::Black,
            die_id: None,
        },
    };
    assert!(enumerate_legal_actions(&state, 0)
        .actions
        .contains(&seal_graveyard));
    apply(&mut state, &mut undo, 0, &seal_graveyard);
    assert!(!state.players[0].has_immediate_spend_mana());
    assert!(state.players[0].pure_mana.is_empty());
    assert_eq!(
        state.map.liberation_sites.get(&pos.key()).unwrap().sealed_by,
        Some(state.players[0].id.clone())
    );
}
