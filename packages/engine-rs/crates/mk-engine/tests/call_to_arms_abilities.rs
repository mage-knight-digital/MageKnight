//! Call to Arms borrows any usable ability of a unit in the offer (Q&A Call to Arms).
use mk_engine::{
    action_pipeline::apply_legal_action, legal_actions::enumerate_legal_actions_with_undo,
    setup::create_solo_game, undo::UndoStack,
};
use mk_types::{
    effect::CardEffect,
    enums::{CombatPhase, Hero, ManaColor, RoundPhase},
    ids::{CardId, CombatInstanceId, EnemyId, UnitId},
    legal_action::LegalAction,
    modifier::{EnemyStat, ModifierEffect, ModifierScope},
    pending::{ActivePending, ChoiceResolution, ContinuationEntry},
    state::{CombatEnemy, CombatState, GameState, ManaToken, ManaTokenSource},
};

const CALL: &str = "call_to_arms";
const WOUND: &str = "wound";
const HERBALIST: &str = "herbalist";
const ILLUSIONISTS: &str = "illusionists";
const UTEM_GUARDSMEN: &str = "utem_guardsmen";
const UTEM_CROSSBOWMEN: &str = "utem_crossbowmen";
const UTEM_SWORDSMEN: &str = "utem_swordsmen";
const SHOCKTROOPS: &str = "shocktroops";
const DELPHANA_MASTERS: &str = "delphana_masters";
const MAGIC_FAMILIARS: &str = "magic_familiars";
const ALTEM_MAGES: &str = "altem_mages";
const PROWLERS: &str = "prowlers";
const SHADOW: &str = "shadow";
const ENEMY_INST_0: &str = "enemy_0";
const ENEMY_INST_1: &str = "enemy_1";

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
    state.players[0].hand = vec![CardId::from(CALL)];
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
            enemy_id: EnemyId::from(PROWLERS),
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
        card_id: CardId::from(CALL),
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
    let mut state = setup(&[HERBALIST]);
    let mut undo = UndoStack::new();
    apply(&mut state, &mut undo, cast_basic());
    apply(&mut state, &mut undo, LegalAction::ResolveChoice { choice_index: 0 });

    assert_eq!(green_tokens(&state), 1, "Herbalist's free Green mana ability should resolve");
    assert!(!state.players[0].pending.has_active());
    assert!(legal(&state, &undo).iter().all(|a| !matches!(a, LegalAction::ResolveChoice { .. })));
}

#[test]
fn costed_ability_is_offered_and_charges_its_mana() {
    let mut state = setup(&[HERBALIST]);
    state.players[0].hand.push(CardId::from(WOUND));
    state.players[0].pure_mana.push(token(ManaColor::Green));
    let mut undo = UndoStack::new();
    apply(&mut state, &mut undo, cast_basic());
    apply(&mut state, &mut undo, LegalAction::ResolveChoice { choice_index: 0 });

    // Heal 2 (Green mana) and Gain Green Mana; Ready Unit has no spent unit to target.
    assert_eq!(offered_ability_indices(&state), vec![0, 2]);
    apply(&mut state, &mut undo, LegalAction::ResolveChoice { choice_index: 0 });

    assert!(!state.players[0].hand.iter().any(|c| c.as_str() == WOUND));
    assert_eq!(green_tokens(&state), 0, "Heal's Green mana cost should be paid");
}

#[test]
fn costed_ability_must_stay_affordable_after_casting() {
    // In combat Illusionists offer only their White-cost cancel; the White token casts the spell.
    let mut state = setup(&[ILLUSIONISTS]);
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
    let mut state = setup(&[UTEM_GUARDSMEN]);
    enter_combat(&mut state, CombatPhase::Block, true);
    assert!(can_cast(&state));

    // Dungeon/Tomb combats disallow units (Q&A Call to Arms S2).
    enter_combat(&mut state, CombatPhase::Block, false);
    assert!(!can_cast(&state));
}

#[test]
fn combat_offers_only_abilities_for_the_current_phase() {
    let mut state = setup(&[UTEM_CROSSBOWMEN]);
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
    let mut state = setup(&[DELPHANA_MASTERS]);
    enter_combat(&mut state, CombatPhase::Block, true);
    for color in [ManaColor::White, ManaColor::Blue, ManaColor::Red, ManaColor::Green] {
        state.players[0].pure_mana.push(token(color));
    }
    assert!(!can_cast(&state));
}

#[test]
fn magic_familiars_are_never_borrowed_in_combat() {
    // Block phase: Magic Familiars' free Block 4 would otherwise be usable.
    let mut state = setup(&[MAGIC_FAMILIARS]);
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
    let mut state = setup(&[ILLUSIONISTS]);
    enter_combat(&mut state, CombatPhase::Block, true);
    state.players[0].pure_mana.push(token(ManaColor::White));
    state.combat.as_mut().unwrap().enemies[0].enemy_id = EnemyId::from(SHADOW);
    assert!(!can_cast(&state), "an Arcane Immune enemy is not a cancel target");

    state.combat.as_mut().unwrap().enemies[0].enemy_id = EnemyId::from(PROWLERS);
    assert!(can_cast(&state));
}

#[test]
fn shocktroops_taunt_is_not_offered() {
    let mut state = setup(&[SHOCKTROOPS]);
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
    let mut state = setup(&[SHOCKTROOPS]);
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
        source_card_id: Some(CardId::from(CALL)),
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
    let mut state = setup(&[UTEM_SWORDSMEN]);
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
        source_card_id: Some(CardId::from(CALL)),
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
        vec![UnitId::from(UTEM_SWORDSMEN)],
        "the borrowed unit stays in the offer"
    );
    assert!(state.players[0].pure_mana.iter().any(|t| t.color == ManaColor::Red));
}

#[test]
fn borrowed_utem_swordsmen_wound_self_ability_matches_attack_phase_only() {
    let mut state = setup(&[UTEM_SWORDSMEN]);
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
        vec![UnitId::from(UTEM_SWORDSMEN)],
        "the borrowed unit stays in the offer"
    );
}

#[test]
fn borrowed_two_step_ability_resumes_the_casting_cards_effects_once_after_both_steps() {
    let mut state = setup(&[ALTEM_MAGES]);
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
        source_card_id: Some(CardId::from(CALL)),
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
    let mut state = setup(&[SHOCKTROOPS, UTEM_CROSSBOWMEN]);
    state.players[0].hand = vec![CardId::from(CALL), CardId::from(CALL)];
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
