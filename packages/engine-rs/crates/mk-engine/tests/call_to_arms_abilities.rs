//! Call to Arms borrows any usable ability of a unit in the offer (Q&A Call to Arms).
use mk_engine::{
    action_pipeline::apply_legal_action, legal_actions::enumerate_legal_actions_with_undo,
    setup::create_solo_game, undo::UndoStack,
};
use mk_types::{
    effect::CardEffect,
    enums::{CombatContext, CombatPhase, Hero, ManaColor, RoundPhase, UnitState},
    hex::HexCoord,
    ids::{CardId, CombatInstanceId, EnemyId, UnitId, UnitInstanceId},
    legal_action::LegalAction,
    modifier::{EnemyStat, ModifierEffect, ModifierScope},
    pending::{ActivePending, ChoiceResolution, ContinuationEntry},
    state::{CombatEnemy, CombatState, GameState, ManaToken, ManaTokenSource, PlayerUnit},
};
use mk_data::cards::{
    CARD_CALL_TO_ARMS, CARD_FIREBALL, CARD_MAGIC_TALENT, CARD_MARCH, CARD_SWIFTNESS,
    CARD_TOME_OF_ALL_SPELLS, CARD_WINGS_OF_WIND, CARD_WOUND,
};
use mk_data::enemies::{ENEMY_PROWLERS, ENEMY_SHADOW};
use mk_data::units::{
    HEROES_ASSAULT_INFLUENCE_COST, UNIT_ALTEM_MAGES, UNIT_DELPHANA_MASTERS, UNIT_HERBALIST,
    UNIT_HEROES, UNIT_HERO_BLUE, UNIT_HERO_GREEN, UNIT_HERO_RED, UNIT_HERO_WHITE,
    UNIT_ILLUSIONISTS, UNIT_MAGIC_FAMILIARS, UNIT_PEASANTS, UNIT_SHOCKTROOPS,
    UNIT_UTEM_CROSSBOWMEN, UNIT_UTEM_GUARDSMEN, UNIT_UTEM_SWORDSMEN,
};

const ENEMY_INST_0: &str = "enemy_0";
const ENEMY_INST_1: &str = "enemy_1";
const OWNED_HERO_INST: &str = "owned_hero_0";

fn token(color: ManaColor) -> ManaToken {
    ManaToken {
        color,
        source: ManaTokenSource::Effect,
        cannot_power_spells: false,
    }
}

/// Solo game with Call to Arms in hand, a white token to cast it, and `units` in the offer.
fn setup(units: &[&str]) -> GameState {
    let mut state = create_solo_game(42, Hero::Arythea);
    state.round_phase = RoundPhase::PlayerTurns;
    state.players[0].hand = vec![CardId::from(CARD_CALL_TO_ARMS)];
    state.offers.units = units.iter().map(|id| UnitId::from(*id)).collect();
    state.source.dice.clear();
    state.players[0].pure_mana = vec![token(ManaColor::White)];
    state
}

fn enter_combat(state: &mut GameState, phase: CombatPhase, units_allowed: bool) {
    state.combat = Some(Box::new(CombatState {
        phase,
        units_allowed,
        enemies: vec![CombatEnemy {
            instance_id: CombatInstanceId::from(ENEMY_INST_0),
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
            origin: Default::default(),
        }],
        ..CombatState::default()
    }));
}

fn add_second_enemy(state: &mut GameState) {
    let combat = state.combat.as_mut().unwrap();
    let mut second = combat.enemies[0].clone();
    second.instance_id = CombatInstanceId::from(ENEMY_INST_1);
    combat.enemies.push(second);
}

fn has_enemy_stat_modifier(state: &GameState, enemy: &str, stat: EnemyStat, amount: i32) -> bool {
    state.active_modifiers.iter().any(|m| {
        matches!(&m.scope, ModifierScope::OneEnemy { enemy_id } if enemy_id == enemy)
            && matches!(m.effect, ModifierEffect::EnemyStat { stat: s, amount: a, .. } if s == stat && a == amount)
    })
}

fn can_cast(state: &GameState) -> bool {
    legal(state, &UndoStack::new()).contains(&cast_basic())
}

/// Ability slots offered by the pending Call to Arms ability choice.
fn offered_ability_indices(state: &GameState) -> Vec<usize> {
    match &state.players[0].pending.active {
        Some(ActivePending::Choice(choice)) => match &choice.resolution {
            ChoiceResolution::CallToArmsAbilitySelect { ability_indices, .. } => {
                ability_indices.clone()
            }
            other => panic!("expected Call to Arms ability choice, got {other:?}"),
        },
        other => panic!("expected a choice, got {other:?}"),
    }
}

fn legal(state: &GameState, undo: &UndoStack) -> Vec<LegalAction> {
    enumerate_legal_actions_with_undo(state, 0, undo).actions
}

fn apply(state: &mut GameState, undo: &mut UndoStack, action: LegalAction) {
    let set = enumerate_legal_actions_with_undo(state, 0, undo);
    assert!(set.actions.contains(&action), "{action:?} not in {:?}", set.actions);
    apply_legal_action(state, undo, 0, &action, set.epoch).unwrap();
}

fn cast_basic() -> LegalAction {
    LegalAction::PlayCardBasic {
        hand_index: 0,
        card_id: CardId::from(CARD_CALL_TO_ARMS),
    }
}

fn green_tokens(state: &GameState) -> usize {
    state.players[0]
        .pure_mana
        .iter()
        .filter(|t| t.color == ManaColor::Green)
        .count()
}

#[test]
fn herbalist_only_offer_grants_its_green_mana_ability() {
    let mut state = setup(&[UNIT_HERBALIST]);
    let mut undo = UndoStack::new();
    apply(&mut state, &mut undo, cast_basic());
    apply(&mut state, &mut undo, LegalAction::ResolveChoice { choice_index: 0 });

    assert_eq!(green_tokens(&state), 1, "Herbalist's free Green mana ability should resolve");
    assert!(!state.players[0].pending.has_active());
    assert!(legal(&state, &undo).iter().all(|a| !matches!(a, LegalAction::ResolveChoice { .. })));
}

#[test]
fn costed_ability_is_offered_and_charges_its_mana() {
    let mut state = setup(&[UNIT_HERBALIST]);
    state.players[0].hand.push(CardId::from(CARD_WOUND));
    state.players[0].pure_mana.push(token(ManaColor::Green));
    let mut undo = UndoStack::new();
    apply(&mut state, &mut undo, cast_basic());
    apply(&mut state, &mut undo, LegalAction::ResolveChoice { choice_index: 0 });

    // Heal 2 (Green mana) and Gain Green Mana; Ready Unit has no spent unit to target.
    assert_eq!(offered_ability_indices(&state), vec![0, 2]);
    apply(&mut state, &mut undo, LegalAction::ResolveChoice { choice_index: 0 });

    assert!(!state.players[0].hand.iter().any(|c| c.as_str() == CARD_WOUND));
    assert_eq!(green_tokens(&state), 0, "Heal's Green mana cost should be paid");
}

#[test]
fn costed_ability_must_stay_affordable_after_casting() {
    // In combat Illusionists offer only their White-cost cancel; the White token casts the spell.
    let mut state = setup(&[UNIT_ILLUSIONISTS]);
    enter_combat(&mut state, CombatPhase::RangedSiege, true);
    assert!(!can_cast(&state));

    state.players[0].pure_mana.push(token(ManaColor::White));
    assert!(can_cast(&state));
    let mut undo = UndoStack::new();
    apply(&mut state, &mut undo, cast_basic());
    apply(&mut state, &mut undo, LegalAction::ResolveChoice { choice_index: 0 });

    assert!(state.players[0].pure_mana.is_empty(), "both White tokens should be spent");
    assert!(!state.players[0].pending.has_active());
}

#[test]
fn not_playable_where_units_are_disallowed() {
    let mut state = setup(&[UNIT_UTEM_GUARDSMEN]);
    enter_combat(&mut state, CombatPhase::Block, true);
    assert!(can_cast(&state));

    // Dungeon/Tomb combats disallow units (Q&A Call to Arms S2).
    enter_combat(&mut state, CombatPhase::Block, false);
    assert!(!can_cast(&state));
}

#[test]
fn combat_offers_only_abilities_for_the_current_phase() {
    let mut state = setup(&[UNIT_UTEM_CROSSBOWMEN]);
    enter_combat(&mut state, CombatPhase::Block, true);
    let mut undo = UndoStack::new();
    apply(&mut state, &mut undo, cast_basic());
    apply(&mut state, &mut undo, LegalAction::ResolveChoice { choice_index: 0 });

    // Attack 3 / Block 3 / Ranged 2: only Block fits the Block phase, so it auto-resolves.
    assert!(!state.players[0].pending.has_active());
    assert_eq!(state.players[0].combat_accumulator.block, 3);
}

#[test]
fn delphana_masters_are_never_borrowed() {
    // Block phase: their enemy-targeting abilities fit any phase and every color is affordable.
    let mut state = setup(&[UNIT_DELPHANA_MASTERS]);
    enter_combat(&mut state, CombatPhase::Block, true);
    for color in [ManaColor::White, ManaColor::Blue, ManaColor::Red, ManaColor::Green] {
        state.players[0].pure_mana.push(token(color));
    }
    assert!(!can_cast(&state));
}

#[test]
fn magic_familiars_are_never_borrowed_in_combat() {
    // Block phase: Magic Familiars' free Block 4 would otherwise be usable.
    let mut state = setup(&[UNIT_MAGIC_FAMILIARS]);
    enter_combat(&mut state, CombatPhase::Block, true);
    assert!(!can_cast(&state));
}

#[test]
fn borrowed_heroes_need_the_assault_payment() {
    let mut state = setup(&[mk_data::units::UNIT_HEROES]);
    enter_combat(&mut state, CombatPhase::Block, true);
    state.combat.as_mut().unwrap().is_at_fortified_site = true;
    assert!(!can_cast(&state));

    state.combat.as_mut().unwrap().paid_heroes_assault_influence = true;
    assert!(can_cast(&state));
}

#[test]
fn illusionists_cancel_is_not_borrowed_without_an_eligible_enemy() {
    // Block phase: Illusionists' only combat ability is the White cancel,
    // which excludes Arcane Immune enemies.
    let mut state = setup(&[UNIT_ILLUSIONISTS]);
    enter_combat(&mut state, CombatPhase::Block, true);
    state.players[0].pure_mana.push(token(ManaColor::White));
    state.combat.as_mut().unwrap().enemies[0].enemy_id = EnemyId::from(ENEMY_SHADOW);
    assert!(!can_cast(&state), "an Arcane Immune enemy is not a cancel target");

    state.combat.as_mut().unwrap().enemies[0].enemy_id = EnemyId::from(ENEMY_PROWLERS);
    assert!(can_cast(&state));
}

#[test]
fn shocktroops_taunt_is_not_offered() {
    let mut state = setup(&[UNIT_SHOCKTROOPS]);
    enter_combat(&mut state, CombatPhase::Block, true);
    let mut undo = UndoStack::new();
    apply(&mut state, &mut undo, cast_basic());
    apply(&mut state, &mut undo, LegalAction::ResolveChoice { choice_index: 0 });

    // Coordinated Fire is ranged-phase only and the `damage_redirect_from_unit`
    // guard drops Taunt, so Weaken resolves on its own against the single enemy.
    assert!(!state.players[0].pending.has_active());
    let combat = state.combat.as_deref().unwrap();
    assert!(combat.damage_redirects.is_empty());
    assert!(has_enemy_stat_modifier(&state, ENEMY_INST_0, EnemyStat::Armor, -1));
    assert!(has_enemy_stat_modifier(&state, ENEMY_INST_0, EnemyStat::Attack, -1));
}

#[test]
fn borrowed_enemy_selection_keeps_the_casting_cards_remaining_effects() {
    let mut state = setup(&[UNIT_SHOCKTROOPS]);
    enter_combat(&mut state, CombatPhase::Block, true);
    add_second_enemy(&mut state);
    let mut undo = UndoStack::new();
    apply(&mut state, &mut undo, cast_basic());
    let Some(ActivePending::Choice(choice)) = state.players[0].pending.active.as_mut() else {
        panic!("expected unit choice")
    };
    choice.continuation.push(ContinuationEntry {
        effect: CardEffect::GainMana {
            color: ManaColor::Red,
            amount: 1,
        },
        source_card_id: Some(CardId::from(CARD_CALL_TO_ARMS)),
    });
    apply(&mut state, &mut undo, LegalAction::ResolveChoice { choice_index: 0 });

    // Weaken has two targets, so it waits for an enemy choice.
    assert!(matches!(
        state.players[0].pending.active,
        Some(ActivePending::SelectCombatEnemy { .. })
    ));
    assert!(state.players[0].pure_mana.is_empty(), "continuation waits for the enemy choice");

    apply(&mut state, &mut undo, LegalAction::ResolveChoice { choice_index: 1 });
    assert!(has_enemy_stat_modifier(&state, ENEMY_INST_1, EnemyStat::Armor, -1));
    assert!(state.players[0].pure_mana.iter().any(|t| t.color == ManaColor::Red));
}

#[test]
fn borrowed_unit_choice_resumes_the_casting_cards_remaining_effects() {
    let mut state = setup(&[UNIT_UTEM_SWORDSMEN]);
    enter_combat(&mut state, CombatPhase::Block, true);
    let mut undo = UndoStack::new();
    apply(&mut state, &mut undo, cast_basic());
    let Some(ActivePending::Choice(choice)) = state.players[0].pending.active.as_mut() else {
        panic!("expected unit choice")
    };
    choice.continuation.push(ContinuationEntry {
        effect: CardEffect::GainMana {
            color: ManaColor::Red,
            amount: 1,
        },
        source_card_id: Some(CardId::from(CARD_CALL_TO_ARMS)),
    });
    apply(&mut state, &mut undo, LegalAction::ResolveChoice { choice_index: 0 });

    // Block 3, or Attack/Block 6 that wounds the unit (Q&A Call to Arms Q6).
    assert_eq!(offered_ability_indices(&state), vec![1, 2]);
    apply(&mut state, &mut undo, LegalAction::ResolveChoice { choice_index: 1 });
    assert!(matches!(
        state.players[0].pending.active,
        Some(ActivePending::UnitAbilityChoice { ref options, wound_self: true, .. })
        if options.as_slice() == [mk_types::pending::UnitAbilityChoiceOption::GainBlock {
            value: 6,
            element: mk_types::enums::Element::Physical,
        }]
    ));
    let choice_indices: Vec<usize> = legal(&state, &undo)
        .into_iter()
        .filter_map(|a| match a {
            LegalAction::ResolveChoice { choice_index } => Some(choice_index),
            _ => None,
        })
        .collect();
    assert_eq!(choice_indices, vec![0], "only Block 6 should be offered in Block phase");
    assert!(state.players[0].pure_mana.is_empty(), "continuation waits for the unit's choice");

    // Option 0 is Block 6.
    apply(&mut state, &mut undo, LegalAction::ResolveChoice { choice_index: 0 });
    assert_eq!(state.players[0].combat_accumulator.block, 6);
    assert_eq!(state.players[0].combat_accumulator.block_elements.physical, 6);
    assert_eq!(state.players[0].combat_accumulator.attack.normal, 0);
    assert_eq!(
        state.offers.units,
        vec![UnitId::from(UNIT_UTEM_SWORDSMEN)],
        "the borrowed unit stays in the offer"
    );
    assert!(state.players[0].pure_mana.iter().any(|t| t.color == ManaColor::Red));
}

#[test]
fn borrowed_utem_swordsmen_wound_self_ability_matches_attack_phase_only() {
    let mut state = setup(&[UNIT_UTEM_SWORDSMEN]);
    enter_combat(&mut state, CombatPhase::Attack, true);
    let mut undo = UndoStack::new();
    apply(&mut state, &mut undo, cast_basic());
    apply(&mut state, &mut undo, LegalAction::ResolveChoice { choice_index: 0 });

    // Attack 3, or Attack/Block 6 that wounds the unit.
    assert_eq!(offered_ability_indices(&state), vec![0, 2]);
    apply(&mut state, &mut undo, LegalAction::ResolveChoice { choice_index: 1 });
    assert!(matches!(
        state.players[0].pending.active,
        Some(ActivePending::UnitAbilityChoice { ref options, wound_self: true, .. })
        if options.as_slice() == [mk_types::pending::UnitAbilityChoiceOption::GainAttack {
            value: 6,
            element: mk_types::enums::Element::Physical,
        }]
    ));
    let choice_indices: Vec<usize> = legal(&state, &undo)
        .into_iter()
        .filter_map(|a| match a {
            LegalAction::ResolveChoice { choice_index } => Some(choice_index),
            _ => None,
        })
        .collect();
    assert_eq!(choice_indices, vec![0], "only Attack 6 should be offered in Attack phase");

    apply(&mut state, &mut undo, LegalAction::ResolveChoice { choice_index: 0 });
    assert!(!state.players[0].pending.has_active());
    assert_eq!(state.players[0].combat_accumulator.attack.normal, 6);
    assert_eq!(state.players[0].combat_accumulator.attack.normal_elements.physical, 6);
    assert_eq!(state.players[0].combat_accumulator.block, 0);
    assert_eq!(
        state.offers.units,
        vec![UnitId::from(UNIT_UTEM_SWORDSMEN)],
        "the borrowed unit stays in the offer"
    );
}

#[test]
fn borrowed_two_step_ability_resumes_the_casting_cards_effects_once_after_both_steps() {
    let mut state = setup(&[UNIT_ALTEM_MAGES]);
    let mut undo = UndoStack::new();
    apply(&mut state, &mut undo, cast_basic());
    let Some(ActivePending::Choice(choice)) = state.players[0].pending.active.as_mut() else {
        panic!("expected Call to Arms choice")
    };
    choice.continuation.push(ContinuationEntry {
        effect: CardEffect::GainMana {
            color: ManaColor::Green,
            amount: 1,
        },
        source_card_id: Some(CardId::from(CARD_CALL_TO_ARMS)),
    });
    // Outside combat only Altem Mages' "gain two mana tokens" ability is usable.
    while matches!(state.players[0].pending.active, Some(ActivePending::Choice(_))) {
        apply(&mut state, &mut undo, LegalAction::ResolveChoice { choice_index: 0 });
    }
    assert!(matches!(
        state.players[0].pending.active,
        Some(ActivePending::UnitAbilityChoice { remaining_choices: 1, .. })
    ));

    // First color (Red): the casting card's Green mana still waits.
    apply(&mut state, &mut undo, LegalAction::ResolveChoice { choice_index: 0 });
    assert!(matches!(
        state.players[0].pending.active,
        Some(ActivePending::UnitAbilityChoice { remaining_choices: 0, .. })
    ));
    assert_eq!(green_tokens(&state), 0, "continuation waits for the second color");

    // Second color (Blue): the continuation runs exactly once.
    apply(&mut state, &mut undo, LegalAction::ResolveChoice { choice_index: 1 });
    assert_eq!(green_tokens(&state), 1);
    let colors: Vec<ManaColor> = state.players[0].pure_mana.iter().map(|t| t.color).collect();
    assert!(colors.contains(&ManaColor::Red) && colors.contains(&ManaColor::Blue));
    assert!(state.players[0].pending.is_empty());
}

#[test]
fn second_borrowed_unit_gets_the_first_borrowed_coordinated_fire_bonus() {
    // Two casts in one combat (e.g. via spell-copying effects): Shocktroops'
    // Coordinated Fire gives every other unit +1, including a later borrowed one.
    let mut state = setup(&[UNIT_SHOCKTROOPS, UNIT_UTEM_CROSSBOWMEN]);
    state.players[0].hand = vec![CardId::from(CARD_CALL_TO_ARMS), CardId::from(CARD_CALL_TO_ARMS)];
    state.players[0].pure_mana.push(token(ManaColor::White));
    enter_combat(&mut state, CombatPhase::RangedSiege, true);
    let mut undo = UndoStack::new();

    apply(&mut state, &mut undo, cast_basic());
    apply(&mut state, &mut undo, LegalAction::ResolveChoice { choice_index: 0 });
    // Coordinated Fire (Ranged 1) or Weaken; Taunt is never offered.
    assert_eq!(offered_ability_indices(&state), vec![0, 1]);
    apply(&mut state, &mut undo, LegalAction::ResolveChoice { choice_index: 0 });
    assert_eq!(state.players[0].combat_accumulator.attack.ranged, 1);

    apply(&mut state, &mut undo, cast_basic());
    // Utem Crossbowmen's Ranged 2 is their only ranged-phase ability.
    apply(&mut state, &mut undo, LegalAction::ResolveChoice { choice_index: 1 });
    assert_eq!(state.players[0].combat_accumulator.attack.ranged, 1 + 2 + 1);
}

fn assert_pay_heroes_disallowed(state: &mut GameState, undo: &mut UndoStack, context: &str) {
    let set = enumerate_legal_actions_with_undo(state, 0, undo);
    assert!(
        !set.actions.contains(&LegalAction::PayHeroesAssaultInfluence),
        "{context}: PayHeroesAssaultInfluence must not be offered"
    );
    assert!(
        apply_legal_action(
            state,
            undo,
            0,
            &LegalAction::PayHeroesAssaultInfluence,
            set.epoch,
        )
        .is_err(),
        "{context}: PayHeroesAssaultInfluence must fail on execution"
    );
}

fn owned_hero(unit_id: &str, state: UnitState, wounded: bool) -> PlayerUnit {
    PlayerUnit {
        instance_id: UnitInstanceId::from(OWNED_HERO_INST),
        unit_id: UnitId::from(unit_id),
        level: 3,
        state,
        wounded,
        poisoned: false,
        used_resistance_this_combat: false,
        used_ability_indices: Vec::new(),
        mana_token: None,
    }
}

#[test]
fn borrowed_heroes_assault_payment_offered_and_unlocks_call_to_arms_without_owned_heroes() {
    let mut state = setup(&[UNIT_HEROES]);
    enter_combat(&mut state, CombatPhase::Block, true);
    state.combat.as_mut().unwrap().is_at_fortified_site = true;
    state.players[0].influence_points = HEROES_ASSAULT_INFLUENCE_COST;
    assert!(state.players[0].units.is_empty());

    let mut undo = UndoStack::new();
    // Unpaid borrowed Heroes remain blocked until PayHeroesAssaultInfluence is paid.
    assert!(!can_cast(&state));
    assert!(
        legal(&state, &undo).contains(&LegalAction::PayHeroesAssaultInfluence),
        "PayHeroesAssaultInfluence should be offered for offered Heroes with castable Call to Arms"
    );

    apply(&mut state, &mut undo, LegalAction::PayHeroesAssaultInfluence);
    assert_eq!(state.players[0].influence_points, 0);
    assert!(state.combat.as_deref().unwrap().paid_heroes_assault_influence);
    assert!(can_cast(&state));

    apply(&mut state, &mut undo, cast_basic());
    apply(&mut state, &mut undo, LegalAction::ResolveChoice { choice_index: 0 });
    assert!(!state.players[0].pending.has_active());
    assert_eq!(state.players[0].combat_accumulator.block, 5);
    assert!(!state.combat.as_deref().unwrap().paid_heroes_assault_influence);
}

#[test]
fn borrowed_heroes_assault_payment_covers_all_four_assault_triggers_and_gates() {
    type AssaultTrigger = (&'static str, fn(&mut CombatState));
    let triggers: [AssaultTrigger; 4] = [
        ("is_at_fortified_site", |c| {
            c.is_at_fortified_site = true;
        }),
        ("assault_origin", |c| {
            c.assault_origin = Some(HexCoord::new(0, 0));
        }),
        ("CooperativeAssault", |c| {
            c.combat_context = CombatContext::CooperativeAssault;
        }),
        ("OtherPlayerFortifiedSite", |c| {
            c.combat_context = CombatContext::OtherPlayerFortifiedSite;
        }),
    ];

    for (label, configure) in triggers {
        let mut state = setup(&[UNIT_HEROES]);
        enter_combat(&mut state, CombatPhase::Block, true);
        configure(state.combat.as_mut().unwrap());
        state.players[0].influence_points = HEROES_ASSAULT_INFLUENCE_COST;

        let mut undo = UndoStack::new();
        assert!(!can_cast(&state), "{label}: unpaid Heroes must stay blocked");
        assert!(
            legal(&state, &undo).contains(&LegalAction::PayHeroesAssaultInfluence),
            "{label}: PayHeroesAssaultInfluence must be offered"
        );

        apply(&mut state, &mut undo, LegalAction::PayHeroesAssaultInfluence);
        assert_eq!(state.players[0].influence_points, 0, "{label}");
        assert!(state.combat.as_deref().unwrap().paid_heroes_assault_influence, "{label}");
        assert!(can_cast(&state), "{label}: Call to Arms unlocked after payment");

        apply(&mut state, &mut undo, cast_basic());
        apply(&mut state, &mut undo, LegalAction::ResolveChoice { choice_index: 0 });
        assert_eq!(state.players[0].combat_accumulator.block, 5, "{label}");
        assert!(
            !state.combat.as_deref().unwrap().paid_heroes_assault_influence,
            "{label}: payment credit consumed"
        );
    }

    // Non-assault combat: Call to Arms works immediately without payment, payment disallowed.
    let mut non_assault = setup(&[UNIT_HEROES]);
    enter_combat(&mut non_assault, CombatPhase::Block, true);
    non_assault.players[0].influence_points = HEROES_ASSAULT_INFLUENCE_COST;
    let mut undo = UndoStack::new();
    assert!(can_cast(&non_assault));
    assert_pay_heroes_disallowed(&mut non_assault, &mut undo, "non-assault");

    // Dungeon/Tomb (units_allowed = false): blocks both PayHeroesAssaultInfluence and Call to Arms.
    let mut dungeon = setup(&[UNIT_HEROES]);
    enter_combat(&mut dungeon, CombatPhase::Block, false);
    dungeon.combat.as_mut().unwrap().is_at_fortified_site = true;
    dungeon.players[0].influence_points = HEROES_ASSAULT_INFLUENCE_COST;
    let mut undo = UndoStack::new();
    assert!(!can_cast(&dungeon));
    assert_pay_heroes_disallowed(&mut dungeon, &mut undo, "units_allowed=false");

    // AssignDamage phase and insufficient influence also reject PayHeroesAssaultInfluence.
    let mut assign_dmg = setup(&[UNIT_HEROES]);
    enter_combat(&mut assign_dmg, CombatPhase::AssignDamage, true);
    assign_dmg.combat.as_mut().unwrap().is_at_fortified_site = true;
    assign_dmg.players[0].influence_points = HEROES_ASSAULT_INFLUENCE_COST;
    let mut undo = UndoStack::new();
    assert_pay_heroes_disallowed(&mut assign_dmg, &mut undo, "AssignDamage phase");

    let mut low_inf = setup(&[UNIT_HEROES]);
    enter_combat(&mut low_inf, CombatPhase::Block, true);
    low_inf.combat.as_mut().unwrap().is_at_fortified_site = true;
    low_inf.players[0].influence_points = HEROES_ASSAULT_INFLUENCE_COST - 1;
    let mut undo = UndoStack::new();
    assert_pay_heroes_disallowed(&mut low_inf, &mut undo, "insufficient influence");
}

#[test]
fn borrowed_hero_white_ranged_requires_post_cast_mana_in_unfortified_assault() {
    // In unfortified RangedSiege, Hero (White)'s only legal ability is RangedAttack 7 (White mana).
    // With 1 White mana total, casting Call to Arms spends it, leaving 0 for RangedAttack 7.
    let mut state = setup(&[UNIT_HERO_WHITE]);
    enter_combat(&mut state, CombatPhase::RangedSiege, true);
    state.combat.as_mut().unwrap().assault_origin = Some(HexCoord::new(0, 0));
    state.players[0].influence_points = HEROES_ASSAULT_INFLUENCE_COST;

    let mut undo = UndoStack::new();
    assert_pay_heroes_disallowed(
        &mut state,
        &mut undo,
        "1 White mana leaves Hero (White) RangedAttack 7 unaffordable",
    );

    // Adding a second White token makes both the spell cast and RangedAttack 7 affordable.
    state.players[0].pure_mana.push(token(ManaColor::White));
    assert!(!can_cast(&state), "unpaid Hero (White) stays blocked before payment");
    assert!(legal(&state, &undo).contains(&LegalAction::PayHeroesAssaultInfluence));

    apply(&mut state, &mut undo, LegalAction::PayHeroesAssaultInfluence);
    assert_eq!(state.players[0].influence_points, 0);
    assert!(state.combat.as_deref().unwrap().paid_heroes_assault_influence);

    apply(&mut state, &mut undo, cast_basic());
    apply(&mut state, &mut undo, LegalAction::ResolveChoice { choice_index: 0 });
    assert!(!state.players[0].pending.has_active());
    assert_eq!(state.players[0].combat_accumulator.attack.ranged, 7);
    assert!(state.players[0].pure_mana.is_empty(), "both White tokens must be spent");
    assert!(!state.combat.as_deref().unwrap().paid_heroes_assault_influence);
}

#[test]
fn fortified_ranged_siege_rejects_pay_heroes_when_offered_heroes_have_no_legal_ability() {
    for hero_id in [UNIT_HERO_WHITE, UNIT_HERO_GREEN] {
        let mut state = setup(&[hero_id]);
        enter_combat(&mut state, CombatPhase::RangedSiege, true);
        state.combat.as_mut().unwrap().is_at_fortified_site = true;
        state.players[0].influence_points = 4;
        state.players[0].pure_mana = vec![
            token(ManaColor::White),
            token(ManaColor::White),
            token(ManaColor::Green),
        ];

        let mut undo = UndoStack::new();
        assert_pay_heroes_disallowed(&mut state, &mut undo, hero_id);

        // With assault payment already satisfied, fortification / phase gating must still
        // block Call to Arms at a fortified site in RangedSiege.
        state.combat.as_mut().unwrap().paid_heroes_assault_influence = true;
        assert!(
            !can_cast(&state),
            "{hero_id}: no fortified RangedSiege ability even with assault payment credit"
        );

        // Removing only fortification (while preserving assault context and credit) must
        // unlock Hero (White)'s RangedAttack 7, while Hero (Green) remains phase-blocked.
        {
            let combat = state.combat.as_mut().unwrap();
            combat.is_at_fortified_site = false;
            combat.assault_origin = Some(HexCoord::new(0, 0));
        }
        assert_eq!(
            can_cast(&state),
            hero_id == UNIT_HERO_WHITE,
            "{hero_id}: unfortified RangedSiege should unlock Hero (White) only"
        );
    }
}

#[test]
fn no_call_to_arms_path_rejects_pay_heroes_assault_influence() {
    // Offered Heroes + 2 Influence + mana, but no Call to Arms / Magic Talent / Tome path.
    let mut state = setup(&[UNIT_HEROES]);
    state.players[0].hand = vec![CardId::from(CARD_MARCH)];
    state.players[0].pure_mana.push(token(ManaColor::White));
    enter_combat(&mut state, CombatPhase::Block, true);
    state.combat.as_mut().unwrap().is_at_fortified_site = true;
    state.players[0].influence_points = HEROES_ASSAULT_INFLUENCE_COST;

    let mut undo = UndoStack::new();
    assert_pay_heroes_disallowed(&mut state, &mut undo, "no Call to Arms path in hand");

    // Call to Arms in hand, but no mana to cast it.
    state.players[0].hand = vec![CardId::from(CARD_CALL_TO_ARMS)];
    state.players[0].pure_mana.clear();
    assert_pay_heroes_disallowed(&mut state, &mut undo, "Call to Arms unpayable");
}

#[test]
fn borrowed_heroes_credit_consumption_and_undo_parity() {
    // Non-Heroes borrow leaves paid_heroes_assault_influence intact; Hero borrow consumes it.
    let mut state = setup(&[UNIT_PEASANTS, UNIT_HERO_RED]);
    state.players[0].hand = vec![
        CardId::from(CARD_CALL_TO_ARMS),
        CardId::from(CARD_CALL_TO_ARMS),
    ];
    state.players[0].pure_mana.push(token(ManaColor::White));
    enter_combat(&mut state, CombatPhase::Block, true);
    state.combat.as_mut().unwrap().is_at_fortified_site = true;
    state.players[0].influence_points = HEROES_ASSAULT_INFLUENCE_COST;

    let mut undo = UndoStack::new();
    apply(&mut state, &mut undo, LegalAction::PayHeroesAssaultInfluence);
    assert!(state.combat.as_deref().unwrap().paid_heroes_assault_influence);

    // 1st Call to Arms borrows Peasants (index 0): credit must stay true.
    apply(&mut state, &mut undo, cast_basic());
    apply(&mut state, &mut undo, LegalAction::ResolveChoice { choice_index: 0 });
    assert_eq!(state.players[0].combat_accumulator.block, 2);
    assert!(
        state.combat.as_deref().unwrap().paid_heroes_assault_influence,
        "borrowing a non-Heroes unit must not consume the Heroes assault payment"
    );

    // 2nd Call to Arms borrows Hero (Red) (index 1): credit resets to false.
    apply(&mut state, &mut undo, cast_basic());
    apply(&mut state, &mut undo, LegalAction::ResolveChoice { choice_index: 1 });
    assert_eq!(state.players[0].combat_accumulator.block, 2 + 5);
    assert!(
        !state.combat.as_deref().unwrap().paid_heroes_assault_influence,
        "borrowing Hero (Red) must consume the Heroes assault payment"
    );

    // Undo parity: undoing Hero borrow -> Call to Arms -> PayHeroesAssaultInfluence restores state.
    let mut undo_state = setup(&[UNIT_HERO_RED]);
    enter_combat(&mut undo_state, CombatPhase::Block, true);
    undo_state.combat.as_mut().unwrap().is_at_fortified_site = true;
    undo_state.players[0].influence_points = HEROES_ASSAULT_INFLUENCE_COST;
    let mut undo_stack = UndoStack::new();

    apply(&mut undo_state, &mut undo_stack, LegalAction::PayHeroesAssaultInfluence);
    apply(&mut undo_state, &mut undo_stack, cast_basic());
    apply(&mut undo_state, &mut undo_stack, LegalAction::ResolveChoice { choice_index: 0 });
    assert_eq!(undo_state.players[0].combat_accumulator.block, 5);
    assert!(!undo_state.combat.as_deref().unwrap().paid_heroes_assault_influence);

    // Undo ResolveChoice: back inside CallToArmsUnitSelect with payment credit restored.
    apply(&mut undo_state, &mut undo_stack, LegalAction::Undo);
    assert_eq!(undo_state.players[0].combat_accumulator.block, 0);
    assert!(undo_state.combat.as_deref().unwrap().paid_heroes_assault_influence);
    assert!(undo_state.players[0].pending.has_active());

    // Undo PlayCardBasic(CallToArms): card & mana restored, payment credit still true.
    apply(&mut undo_state, &mut undo_stack, LegalAction::Undo);
    assert!(!undo_state.players[0].pending.has_active());
    assert_eq!(undo_state.players[0].hand, vec![CardId::from(CARD_CALL_TO_ARMS)]);
    assert_eq!(undo_state.players[0].pure_mana.len(), 1);
    assert_eq!(undo_state.players[0].influence_points, 0);
    assert!(undo_state.combat.as_deref().unwrap().paid_heroes_assault_influence);

    // Undo PayHeroesAssaultInfluence: 2 Influence restored and payment flag false again.
    apply(&mut undo_state, &mut undo_stack, LegalAction::Undo);
    assert_eq!(undo_state.players[0].influence_points, HEROES_ASSAULT_INFLUENCE_COST);
    assert!(!undo_state.combat.as_deref().unwrap().paid_heroes_assault_influence);
    assert!(!can_cast(&undo_state));
    assert!(legal(&undo_state, &undo_stack).contains(&LegalAction::PayHeroesAssaultInfluence));
}

#[test]
fn borrowed_heroes_via_magic_talent_basic_positive_and_negative_cases() {
    // Negative 1: Call to Arms not in offers.spells.
    let mut no_offer_spell = setup(&[UNIT_HEROES]);
    no_offer_spell.players[0].hand = vec![
        CardId::from(CARD_MAGIC_TALENT),
        CardId::from(CARD_SWIFTNESS),
    ];
    no_offer_spell.offers.spells = vec![CardId::from(CARD_FIREBALL)];
    no_offer_spell.players[0].pure_mana = vec![token(ManaColor::White), token(ManaColor::White)];
    enter_combat(&mut no_offer_spell, CombatPhase::Block, true);
    no_offer_spell.combat.as_mut().unwrap().is_at_fortified_site = true;
    no_offer_spell.players[0].influence_points = HEROES_ASSAULT_INFLUENCE_COST;
    let mut undo = UndoStack::new();
    assert_pay_heroes_disallowed(&mut no_offer_spell, &mut undo, "MagicTalent without CallToArms in offer");

    // Negative 2: No other White card in hand (only Green, Wound, colorless Artifact).
    let mut wrong_color = setup(&[UNIT_HEROES]);
    wrong_color.players[0].hand = vec![
        CardId::from(CARD_MAGIC_TALENT),
        CardId::from(CARD_MARCH),
        CardId::from(CARD_WOUND),
        CardId::from(CARD_TOME_OF_ALL_SPELLS),
    ];
    wrong_color.offers.spells = vec![CardId::from(CARD_CALL_TO_ARMS)];
    wrong_color.players[0].pure_mana = vec![token(ManaColor::White), token(ManaColor::White)];
    enter_combat(&mut wrong_color, CombatPhase::Block, true);
    wrong_color.combat.as_mut().unwrap().is_at_fortified_site = true;
    wrong_color.players[0].influence_points = HEROES_ASSAULT_INFLUENCE_COST;
    let mut undo = UndoStack::new();
    assert_pay_heroes_disallowed(&mut wrong_color, &mut undo, "MagicTalent without White discard");

    // Negative 3: Insufficient post-cast mana for Hero (White) RangedAttack 7 in unfortified RangedSiege.
    let mut low_mana = setup(&[UNIT_HERO_WHITE]);
    low_mana.players[0].hand = vec![
        CardId::from(CARD_MAGIC_TALENT),
        CardId::from(CARD_SWIFTNESS),
    ];
    low_mana.offers.spells = vec![CardId::from(CARD_CALL_TO_ARMS)];
    low_mana.players[0].pure_mana = vec![token(ManaColor::White)];
    enter_combat(&mut low_mana, CombatPhase::RangedSiege, true);
    low_mana.combat.as_mut().unwrap().assault_origin = Some(HexCoord::new(0, 0));
    low_mana.players[0].influence_points = HEROES_ASSAULT_INFLUENCE_COST;
    let mut undo = UndoStack::new();
    assert_pay_heroes_disallowed(
        &mut low_mana,
        &mut undo,
        "MagicTalent with only 1 White mana for Hero (White) RangedAttack 7",
    );

    // Positive 1: 2 White mana unlocks PayHeroesAssaultInfluence -> MagicTalent -> CallToArms -> Hero (White) Ranged 7.
    low_mana.players[0].pure_mana.push(token(ManaColor::White));
    let play_mt = LegalAction::PlayCardBasic {
        hand_index: 0,
        card_id: CardId::from(CARD_MAGIC_TALENT),
    };
    assert!(
        !legal(&low_mana, &undo).contains(&play_mt),
        "MagicTalent basic must not be playable before paying for Heroes"
    );
    assert!(legal(&low_mana, &undo).contains(&LegalAction::PayHeroesAssaultInfluence));

    apply(&mut low_mana, &mut undo, LegalAction::PayHeroesAssaultInfluence);
    assert!(legal(&low_mana, &undo).contains(&play_mt));
    apply(&mut low_mana, &mut undo, play_mt);
    // Single White discard (Swiftness) and single castable spell (CallToArms Basic) auto-advance to unit choice.
    apply(&mut low_mana, &mut undo, LegalAction::ResolveChoice { choice_index: 0 });
    assert!(!low_mana.players[0].pending.has_active());
    assert_eq!(low_mana.players[0].combat_accumulator.attack.ranged, 7);
    assert!(low_mana.players[0].pure_mana.is_empty());
    assert!(!low_mana.combat.as_deref().unwrap().paid_heroes_assault_influence);

    // Positive 2: MagicTalent also accepts a White Spell (Wings of Wind) as its discard.
    let mut spell_discard = setup(&[UNIT_HEROES]);
    spell_discard.players[0].hand = vec![
        CardId::from(CARD_MAGIC_TALENT),
        CardId::from(CARD_WINGS_OF_WIND),
    ];
    spell_discard.offers.spells = vec![CardId::from(CARD_CALL_TO_ARMS)];
    spell_discard.players[0].pure_mana = vec![token(ManaColor::White)];
    enter_combat(&mut spell_discard, CombatPhase::Block, true);
    spell_discard.combat.as_mut().unwrap().is_at_fortified_site = true;
    spell_discard.players[0].influence_points = HEROES_ASSAULT_INFLUENCE_COST;
    let mut undo = UndoStack::new();
    assert!(legal(&spell_discard, &undo).contains(&LegalAction::PayHeroesAssaultInfluence));
    apply(&mut spell_discard, &mut undo, LegalAction::PayHeroesAssaultInfluence);
    apply(
        &mut spell_discard,
        &mut undo,
        LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_MAGIC_TALENT),
        },
    );
    apply(&mut spell_discard, &mut undo, LegalAction::ResolveChoice { choice_index: 0 });
    assert_eq!(spell_discard.players[0].combat_accumulator.block, 5);
    assert!(!spell_discard.combat.as_deref().unwrap().paid_heroes_assault_influence);
}

#[test]
fn borrowed_heroes_via_tome_of_all_spells_basic_positive_and_negative_cases() {
    // Negative 1: Call to Arms not in offers.spells.
    let mut no_offer = setup(&[UNIT_HEROES]);
    no_offer.players[0].hand = vec![
        CardId::from(CARD_TOME_OF_ALL_SPELLS),
        CardId::from(CARD_SWIFTNESS),
    ];
    no_offer.offers.spells = vec![CardId::from(CARD_FIREBALL)];
    no_offer.players[0].pure_mana.clear();
    enter_combat(&mut no_offer, CombatPhase::Block, true);
    no_offer.combat.as_mut().unwrap().is_at_fortified_site = true;
    no_offer.players[0].influence_points = HEROES_ASSAULT_INFLUENCE_COST;
    let mut undo = UndoStack::new();
    assert_pay_heroes_disallowed(&mut no_offer, &mut undo, "Tome without CallToArms in offer");

    // Negative 2: White Spell (not an ActionCard) is ineligible for TomeOfAllSpells.
    let mut spell_only = setup(&[UNIT_HEROES]);
    spell_only.players[0].hand = vec![
        CardId::from(CARD_TOME_OF_ALL_SPELLS),
        CardId::from(CARD_WINGS_OF_WIND),
    ];
    spell_only.offers.spells = vec![CardId::from(CARD_CALL_TO_ARMS)];
    spell_only.players[0].pure_mana.clear();
    enter_combat(&mut spell_only, CombatPhase::Block, true);
    spell_only.combat.as_mut().unwrap().is_at_fortified_site = true;
    spell_only.players[0].influence_points = HEROES_ASSAULT_INFLUENCE_COST;
    let mut undo = UndoStack::new();
    assert_pay_heroes_disallowed(
        &mut spell_only,
        &mut undo,
        "Tome cannot discard a Spell (requires ActionCards scope)",
    );

    // Negative 3: Non-White ActionCard (March) cannot select White Call to Arms.
    let mut wrong_color = setup(&[UNIT_HEROES]);
    wrong_color.players[0].hand = vec![
        CardId::from(CARD_TOME_OF_ALL_SPELLS),
        CardId::from(CARD_MARCH),
    ];
    wrong_color.offers.spells = vec![CardId::from(CARD_CALL_TO_ARMS)];
    wrong_color.players[0].pure_mana.clear();
    enter_combat(&mut wrong_color, CombatPhase::Block, true);
    wrong_color.combat.as_mut().unwrap().is_at_fortified_site = true;
    wrong_color.players[0].influence_points = HEROES_ASSAULT_INFLUENCE_COST;
    let mut undo = UndoStack::new();
    assert_pay_heroes_disallowed(&mut wrong_color, &mut undo, "Tome without White ActionCard");

    // Negative 4 + Positive 1: Tome casts CallToArms for free, so Hero (White) RangedAttack 7
    // needs 1 White mana (fails with 0, succeeds with 1 — unlike direct/MagicTalent which need 2).
    let mut ranged = setup(&[UNIT_HERO_WHITE]);
    ranged.players[0].hand = vec![
        CardId::from(CARD_TOME_OF_ALL_SPELLS),
        CardId::from(CARD_SWIFTNESS),
    ];
    ranged.offers.spells = vec![CardId::from(CARD_CALL_TO_ARMS)];
    ranged.players[0].pure_mana.clear();
    enter_combat(&mut ranged, CombatPhase::RangedSiege, true);
    ranged.combat.as_mut().unwrap().combat_context = CombatContext::CooperativeAssault;
    ranged.players[0].influence_points = HEROES_ASSAULT_INFLUENCE_COST;
    let mut undo = UndoStack::new();
    assert_pay_heroes_disallowed(
        &mut ranged,
        &mut undo,
        "Tome with 0 mana cannot pay Hero (White) RangedAttack 7",
    );

    ranged.players[0].pure_mana.push(token(ManaColor::White));
    assert!(legal(&ranged, &undo).contains(&LegalAction::PayHeroesAssaultInfluence));
    apply(&mut ranged, &mut undo, LegalAction::PayHeroesAssaultInfluence);
    apply(
        &mut ranged,
        &mut undo,
        LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_TOME_OF_ALL_SPELLS),
        },
    );
    // SelectCard: Swiftness is now at hand_index 0.
    apply(&mut ranged, &mut undo, LegalAction::ResolveTomeOfAllSpells { selection_index: 0 });
    // SelectSpell: Call to Arms is at index 0.
    apply(&mut ranged, &mut undo, LegalAction::ResolveTomeOfAllSpells { selection_index: 0 });
    // CallToArmsUnitSelect: Hero (White) is at index 0.
    apply(&mut ranged, &mut undo, LegalAction::ResolveChoice { choice_index: 0 });
    assert!(!ranged.players[0].pending.has_active());
    assert_eq!(ranged.players[0].combat_accumulator.attack.ranged, 7);
    assert!(ranged.players[0].pure_mana.is_empty());
    assert!(!ranged.combat.as_deref().unwrap().paid_heroes_assault_influence);

    // Positive 2: Free Heroes ability via Tome works with zero mana.
    let mut free_ability = setup(&[UNIT_HERO_BLUE]);
    free_ability.players[0].hand = vec![
        CardId::from(CARD_TOME_OF_ALL_SPELLS),
        CardId::from(CARD_SWIFTNESS),
    ];
    free_ability.offers.spells = vec![CardId::from(CARD_CALL_TO_ARMS)];
    free_ability.players[0].pure_mana.clear();
    enter_combat(&mut free_ability, CombatPhase::Block, true);
    free_ability.combat.as_mut().unwrap().is_at_fortified_site = true;
    free_ability.players[0].influence_points = HEROES_ASSAULT_INFLUENCE_COST;
    let mut undo = UndoStack::new();
    assert!(legal(&free_ability, &undo).contains(&LegalAction::PayHeroesAssaultInfluence));
    apply(&mut free_ability, &mut undo, LegalAction::PayHeroesAssaultInfluence);
    apply(
        &mut free_ability,
        &mut undo,
        LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_TOME_OF_ALL_SPELLS),
        },
    );
    apply(&mut free_ability, &mut undo, LegalAction::ResolveTomeOfAllSpells { selection_index: 0 });
    apply(&mut free_ability, &mut undo, LegalAction::ResolveTomeOfAllSpells { selection_index: 0 });
    apply(&mut free_ability, &mut undo, LegalAction::ResolveChoice { choice_index: 0 });
    assert_eq!(free_ability.players[0].combat_accumulator.block, 5);
    assert!(!free_ability.combat.as_deref().unwrap().paid_heroes_assault_influence);
}

#[test]
fn mixed_owned_and_borrowed_heroes_assault_payment_flow() {
    // Case A: Owned Hero is spent (unusable), but offered Hero is borrowable via Call to Arms.
    let mut spent_owned = setup(&[UNIT_HERO_RED]);
    spent_owned.players[0].units.push(owned_hero(UNIT_HERO_BLUE, UnitState::Spent, false));
    enter_combat(&mut spent_owned, CombatPhase::Block, true);
    spent_owned.combat.as_mut().unwrap().is_at_fortified_site = true;
    spent_owned.players[0].influence_points = HEROES_ASSAULT_INFLUENCE_COST;
    let mut undo = UndoStack::new();
    assert!(legal(&spent_owned, &undo).contains(&LegalAction::PayHeroesAssaultInfluence));
    apply(&mut spent_owned, &mut undo, LegalAction::PayHeroesAssaultInfluence);
    apply(&mut spent_owned, &mut undo, cast_basic());
    apply(&mut spent_owned, &mut undo, LegalAction::ResolveChoice { choice_index: 0 });
    assert_eq!(spent_owned.players[0].combat_accumulator.block, 5);
    assert!(!spent_owned.combat.as_deref().unwrap().paid_heroes_assault_influence);

    // Case B: Ready owned Hero + borrowable offered Hero both need separate 2-Influence payments.
    let mut mixed = setup(&[UNIT_HERO_RED]);
    mixed.players[0].units.push(owned_hero(UNIT_HERO_BLUE, UnitState::Ready, false));
    enter_combat(&mut mixed, CombatPhase::Block, true);
    mixed.combat.as_mut().unwrap().is_at_fortified_site = true;
    mixed.players[0].influence_points = HEROES_ASSAULT_INFLUENCE_COST * 2;
    let mut undo = UndoStack::new();

    let activate_owned = LegalAction::ActivateUnit {
        unit_instance_id: UnitInstanceId::from(OWNED_HERO_INST),
        ability_index: 1,
    };
    assert!(!can_cast(&mixed));
    assert!(!legal(&mixed, &undo).contains(&activate_owned));

    // 1st payment unlocks both; borrowing Hero (Red) consumes the credit.
    apply(&mut mixed, &mut undo, LegalAction::PayHeroesAssaultInfluence);
    assert_eq!(mixed.players[0].influence_points, HEROES_ASSAULT_INFLUENCE_COST);
    assert!(can_cast(&mixed));
    assert!(legal(&mixed, &undo).contains(&activate_owned));

    apply(&mut mixed, &mut undo, cast_basic());
    apply(&mut mixed, &mut undo, LegalAction::ResolveChoice { choice_index: 0 });
    assert_eq!(mixed.players[0].combat_accumulator.block, 5);
    assert!(!mixed.combat.as_deref().unwrap().paid_heroes_assault_influence);
    assert!(
        !legal(&mixed, &undo).contains(&activate_owned),
        "owned Hero must be re-blocked after borrowed Hero consumed the payment credit"
    );

    // 2nd payment unlocks the owned Hero.
    assert!(legal(&mixed, &undo).contains(&LegalAction::PayHeroesAssaultInfluence));
    apply(&mut mixed, &mut undo, LegalAction::PayHeroesAssaultInfluence);
    assert_eq!(mixed.players[0].influence_points, 0);
    apply(&mut mixed, &mut undo, activate_owned);
    assert_eq!(mixed.players[0].combat_accumulator.block, 10);
    assert_eq!(mixed.players[0].units[0].state, UnitState::Spent);
    assert!(!mixed.combat.as_deref().unwrap().paid_heroes_assault_influence);
}
