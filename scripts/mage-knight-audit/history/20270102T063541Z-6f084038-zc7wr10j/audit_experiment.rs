// Standalone Rotation 2 audit experiment for the `nested-choice` topic.
//
// Investigates multi-step continuation, CardBoost, Maximal Effect, Blood of Ancients,
// Circlet of Proficiency, Tome of All Spells, and Mysterious Box nested-choice behavior
// using `apply_checked_action` and exported `mk_data` constants only.

use mk_data::cards::{
    CARD_BANNER_OF_COMMAND, CARD_BLOOD_OF_ANCIENTS, CARD_BRAEVALAR_DRUIDIC_PATHS,
    CARD_BRAEVALAR_ONE_WITH_THE_LAND, CARD_CHILLING_STARE, CARD_CIRCLET_OF_PROFICIENCY,
    CARD_CONCENTRATION, CARD_CURE, CARD_DECOMPOSE, CARD_DETERMINATION, CARD_DODGE_AND_WEAVE,
    CARD_DRUIDIC_STAFF, CARD_FIREBALL, CARD_FIRE_BOLT, CARD_FROST_BRIDGE,
    CARD_GOLDYX_WILL_FOCUS, CARD_IMPROVISATION, CARD_MAGIC_TALENT, CARD_MANA_CLAIM, CARD_MARCH,
    CARD_MAXIMAL_EFFECT, CARD_MEDITATION, CARD_MYSTERIOUS_BOX, CARD_POWER_OF_CRYSTALS,
    CARD_PURE_MAGIC, CARD_RAGE, CARD_REGENERATION, CARD_RESTORATION, CARD_SONG_OF_WIND,
    CARD_STAMINA, CARD_STOUT_RESOLVE, CARD_SWIFTNESS, CARD_TOME_OF_ALL_SPELLS, CARD_TRAINING,
    CARD_TRANQUILITY, CARD_WOLFHAWK_TIRELESSNESS, CARD_WOUND,
};
use mk_data::enemies::{ENEMY_DIGGERS, ENEMY_PROWLERS};
use mk_data::enemy_piles::format_enemy_token_id;
use mk_data::scenarios::{first_reconnaissance, SCENARIO_FIRST_RECONNAISSANCE};
use mk_data::skills::{
    SKILL_ARYTHEA_INVOCATION, SKILL_BRAEVALAR_FORKED_LIGHTNING, SKILL_KRANG_CURSE,
    SKILL_KRANG_MASTER_OF_CHAOS, SKILL_TOVAK_I_FEEL_NO_PAIN, SKILL_WOLFHAWK_DUELING,
};
use mk_data::tactics::TACTIC_GREAT_START;
use mk_data::units::{UNIT_FORESTERS, UNIT_GUARDIAN_GOLEMS, UNIT_PEASANTS};
use mk_engine::{
    action_pipeline::apply_checked_action,
    combat::{execute_enter_combat, EnterCombatOptions},
    legal_actions::enumerate_legal_actions_with_undo,
    setup::{create_solo_game, create_solo_game_with_scenario, place_initial_tiles},
    undo::UndoStack,
};
use mk_types::{
    enums::{CombatPhase, Hero, ManaColor, SidewaysAs, Terrain, UnitState},
    hex::HexCoord,
    ids::{CardId, EnemyTokenId, SkillId, SourceDieId, UnitId, UnitInstanceId},
    legal_action::LegalAction as A,
    modifier::ModifierEffect,
    pending::{ActivePending, ChoiceResolution},
    scoring::ExpansionId,
    state::{GameState, ManaToken, ManaTokenSource, PlayerUnit, SourceDie},
};

fn checked(state: &mut GameState, undo: &mut UndoStack, action: &A) {
    let epoch = state.action_epoch;
    apply_checked_action(state, undo, 0, action, epoch)
        .unwrap_or_else(|err| panic!("checked action {action:?} failed: {err:?}"));
}

fn legal_actions(state: &GameState, undo: &UndoStack) -> Vec<A> {
    enumerate_legal_actions_with_undo(state, 0, undo).actions
}

fn find_checked(state: &GameState, undo: &UndoStack, pred: impl Fn(&A) -> bool) -> A {
    let all = legal_actions(state, undo);
    all.iter()
        .find(|a| pred(a))
        .cloned()
        .unwrap_or_else(|| panic!("expected matching legal action; available: {all:?}"))
}

fn push_token(state: &mut GameState, color: ManaColor) {
    state.players[0].pure_mana.push(ManaToken {
        color,
        source: ManaTokenSource::Effect,
        cannot_power_spells: false,
    });
}

fn make_unit(instance_id: &str, unit_id: &str, level: u8) -> PlayerUnit {
    PlayerUnit {
        instance_id: UnitInstanceId::from(instance_id),
        unit_id: UnitId::from(unit_id),
        level,
        state: UnitState::Ready,
        wounded: false,
        poisoned: false,
        used_resistance_this_combat: false,
        used_ability_indices: Vec::new(),
        mana_token: None,
    }
}

fn setup_solo_turn(seed: u32, hero: Hero) -> (GameState, UndoStack) {
    let mut cfg = first_reconnaissance();
    cfg.enabled_expansions = vec![ExpansionId::LostLegion, ExpansionId::ShadesOfTezla];
    let mut state =
        create_solo_game_with_scenario(seed, hero, cfg, SCENARIO_FIRST_RECONNAISSANCE);
    place_initial_tiles(&mut state);
    let mut undo = UndoStack::new();
    checked(
        &mut state,
        &mut undo,
        &A::SelectTactic {
            tactic_id: TACTIC_GREAT_START.into(),
        },
    );
    (state, undo)
}

fn advance_combat_to_phase(state: &mut GameState, undo: &mut UndoStack, target_phase: CombatPhase) {
    while state.combat.as_ref().unwrap().phase != target_phase {
        let phase = state.combat.as_ref().unwrap().phase;
        if phase == CombatPhase::AssignDamage {
            if let Some(assign) = legal_actions(state, undo)
                .into_iter()
                .find(|a| matches!(a, A::AssignDamageToHero { .. }))
            {
                checked(state, undo, &assign);
            } else {
                checked(state, undo, &A::EndCombatPhase);
            }
        } else {
            checked(state, undo, &A::EndCombatPhase);
        }
    }
}

fn setup_solo_combat(
    seed: u32,
    hero: Hero,
    enemies: &[&str],
    target_phase: CombatPhase,
) -> (GameState, UndoStack) {
    let (mut state, mut undo) = setup_solo_turn(seed, hero);
    let tokens: Vec<EnemyTokenId> = enemies
        .iter()
        .enumerate()
        .map(|(i, id)| EnemyTokenId::from(format_enemy_token_id(id, (i + 1) as u32)))
        .collect();
    execute_enter_combat(
        &mut state,
        0,
        &tokens,
        false,
        None,
        EnterCombatOptions::default(),
    )
    .expect("enter combat");
    advance_combat_to_phase(&mut state, &mut undo, target_phase);
    (state, undo)
}

/// Enter combat against a single `ENEMY_DIGGERS` (Attack 3) and legally block it in Block
/// phase using powered `CARD_DETERMINATION` so the hero reaches `CombatPhase::Attack` with
/// zero wounds taken before the Attack phase.
fn setup_solo_combat_attack_after_clean_block(seed: u32, hero: Hero) -> (GameState, UndoStack) {
    let (mut state, mut undo) =
        setup_solo_combat(seed, hero, &[ENEMY_DIGGERS], CombatPhase::Block);
    state.source.dice.clear();
    state.players[0].pure_mana.clear();
    push_token(&mut state, ManaColor::Blue);
    state.players[0].hand = vec![CardId::from(CARD_DETERMINATION)];
    let play_det = find_checked(&state, &undo, |a| {
        matches!(a, A::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_DETERMINATION)
    });
    checked(&mut state, &mut undo, &play_det);
    let declare_block = find_checked(&state, &undo, |a| matches!(a, A::DeclareBlock { .. }));
    checked(&mut state, &mut undo, &declare_block);
    advance_combat_to_phase(&mut state, &mut undo, CombatPhase::Attack);
    assert_eq!(state.combat.as_ref().unwrap().phase, CombatPhase::Attack);
    assert!(state.combat.as_ref().unwrap().wounds_to_hand_by_player.is_empty());
    (state, undo)
}

fn hand_wounds(state: &GameState) -> usize {
    state.players[0]
        .hand
        .iter()
        .filter(|c| c.as_str() == CARD_WOUND)
        .count()
}

// =============================================================================
// Defect Group 1: Composite / wrapper card plays bypass the combat healing ban
// (`Maximal Effect`, `Blood of Ancients` Powered, `Concentration` + `Tranquility`),
// and `apply_gain_healing` heals Wounds mid-combat.
// =============================================================================

#[test]
fn bug_maximal_effect_regeneration_heals_wounds_in_combat() {
    // Injected hand in Combat Block.
    let (mut state, mut undo) =
        setup_solo_combat(301, Hero::Arythea, &[ENEMY_DIGGERS], CombatPhase::Block);
    state.players[0].hand = vec![
        CardId::from(CARD_MAXIMAL_EFFECT),
        CardId::from(CARD_REGENERATION),
        CardId::from(CARD_RAGE),
        CardId::from(CARD_WOUND),
        CardId::from(CARD_WOUND),
        CardId::from(CARD_WOUND),
    ];

    let play_me = find_checked(&state, &undo, |a| {
        matches!(a, A::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_MAXIMAL_EFFECT)
    });
    checked(&mut state, &mut undo, &play_me);

    let regen_idx = state.players[0]
        .hand
        .iter()
        .position(|c| c.as_str() == CARD_REGENERATION)
        .unwrap();
    let actions = legal_actions(&state, &undo);

    // Rulebook lines 314, 396, 639: healing effects cannot be played during combat,
    // and composite effects (Maximal Effect) must respect all limitations of played effects.
    let offers_regen = actions.contains(&A::ResolveMaximalEffect {
        hand_index: regen_idx,
    });
    if offers_regen {
        checked(
            &mut state,
            &mut undo,
            &A::ResolveMaximalEffect {
                hand_index: regen_idx,
            },
        );
    }
    assert!(
        !offers_regen && hand_wounds(&state) == 3,
        "Maximal Effect must not allow selecting Regeneration in combat or heal Wounds mid-combat (offers_regen={offers_regen}, wounds_remaining={})",
        hand_wounds(&state)
    );
}

#[test]
fn bug_maximal_effect_tranquility_playable_in_combat() {
    // Injected hand in Combat Block.
    let (mut state, mut undo) =
        setup_solo_combat(302, Hero::Arythea, &[ENEMY_DIGGERS], CombatPhase::Block);
    state.players[0].hand = vec![
        CardId::from(CARD_MAXIMAL_EFFECT),
        CardId::from(CARD_TRANQUILITY),
        CardId::from(CARD_RAGE),
    ];
    let initial_deck = state.players[0].deck.len();

    let play_me = find_checked(&state, &undo, |a| {
        matches!(a, A::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_MAXIMAL_EFFECT)
    });
    checked(&mut state, &mut undo, &play_me);

    let tranq_idx = state.players[0]
        .hand
        .iter()
        .position(|c| c.as_str() == CARD_TRANQUILITY)
        .unwrap();
    let actions = legal_actions(&state, &undo);

    let offers_tranq = actions.contains(&A::ResolveMaximalEffect {
        hand_index: tranq_idx,
    });
    if offers_tranq {
        checked(
            &mut state,
            &mut undo,
            &A::ResolveMaximalEffect {
                hand_index: tranq_idx,
            },
        );
    }
    assert!(
        !offers_tranq && state.players[0].deck.len() == initial_deck,
        "Maximal Effect must not allow playing healing-icon card Tranquility in combat (offers_tranq={offers_tranq}, drew={})",
        initial_deck.saturating_sub(state.players[0].deck.len())
    );
}

#[test]
fn bug_blood_of_ancients_powered_regeneration_heals_wounds_in_combat() {
    // Injected hand + AA offer in Combat Block.
    let (mut state, mut undo) =
        setup_solo_combat(303, Hero::Arythea, &[ENEMY_DIGGERS], CombatPhase::Block);
    state.source.dice.clear();
    state.players[0].pure_mana.clear();
    push_token(&mut state, ManaColor::Red);
    state.offers.advanced_actions = vec![CardId::from(CARD_REGENERATION), CardId::from(CARD_FIRE_BOLT)];
    state.players[0].hand = vec![
        CardId::from(CARD_BLOOD_OF_ANCIENTS),
        CardId::from(CARD_WOUND),
        CardId::from(CARD_WOUND),
    ];

    let play_boa = find_checked(&state, &undo, |a| {
        matches!(a, A::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_BLOOD_OF_ANCIENTS)
    });
    checked(&mut state, &mut undo, &play_boa);
    // Wound destination: 1 = discard (keeps the 2 hand wounds intact before AA resolution).
    checked(&mut state, &mut undo, &A::ResolveChoice { choice_index: 1 });

    // Offer index 0 is Regeneration (Healing-only AA).
    let actions = legal_actions(&state, &undo);
    let offers_regen = actions.contains(&A::ResolveChoice { choice_index: 0 });
    if offers_regen {
        checked(&mut state, &mut undo, &A::ResolveChoice { choice_index: 0 });
    }
    assert!(
        !offers_regen && hand_wounds(&state) == 2,
        "Blood of Ancients (Powered) must not allow selecting Regeneration in combat or heal Wounds mid-combat (offers_regen={offers_regen}, wounds_remaining={})",
        hand_wounds(&state)
    );
}

#[test]
fn bug_from_setup_concentration_tranquility_playable_in_combat() {
    // Pure `from_setup` legal trace (Seed 4, Arythea, First Reconnaissance, Turn 1, ZERO injection).
    let mut state = create_solo_game(4, Hero::Arythea);
    place_initial_tiles(&mut state);
    let mut undo = UndoStack::new();
    checked(
        &mut state,
        &mut undo,
        &A::SelectTactic {
            tactic_id: TACTIC_GREAT_START.into(),
        },
    );

    // Spend the 5 non-Concentration/Tranquility cards sideways for Move, march to the rampaging
    // Orc Marauder at (3, -3), challenge it, and enter Combat Block phase.
    let setup_trace = [
        A::PlayCardSideways {
            hand_index: 1,
            card_id: CardId::from(CARD_RAGE),
            sideways_as: SidewaysAs::Move,
        },
        A::PlayCardSideways {
            hand_index: 2,
            card_id: CardId::from(mk_data::cards::CARD_MANA_DRAW),
            sideways_as: SidewaysAs::Move,
        },
        A::PlayCardSideways {
            hand_index: 2,
            card_id: CardId::from(CARD_IMPROVISATION),
            sideways_as: SidewaysAs::Move,
        },
        A::Move {
            target: HexCoord::new(1, -1),
            cost: 3,
        },
        A::PlayCardSideways {
            hand_index: 2,
            card_id: CardId::from(mk_data::cards::CARD_THREATEN),
            sideways_as: SidewaysAs::Move,
        },
        A::PlayCardSideways {
            hand_index: 2,
            card_id: CardId::from(mk_data::cards::CARD_CRYSTALLIZE),
            sideways_as: SidewaysAs::Move,
        },
        A::Move {
            target: HexCoord::new(2, -2),
            cost: 2,
        },
        A::ChallengeRampaging {
            hex: HexCoord::new(3, -3),
        },
        A::EndCombatPhase,
    ];
    for act in &setup_trace {
        checked(&mut state, &mut undo, act);
    }

    assert_eq!(state.combat.as_ref().unwrap().phase, CombatPhase::Block);
    assert_eq!(
        state.players[0].hand,
        vec![CardId::from(CARD_TRANQUILITY), CardId::from(CARD_CONCENTRATION)]
    );

    // Control check in the exact same pure `from_setup` state: direct Tranquility is forbidden.
    let actions = legal_actions(&state, &undo);
    assert!(
        !actions.iter().any(|a| matches!(
            a,
            A::PlayCardBasic { card_id, .. } | A::PlayCardPowered { card_id, .. }
                if card_id.as_str() == CARD_TRANQUILITY
        )),
        "direct Tranquility is forbidden in combat"
    );

    // Bug: `has_playable_card_boost_target` omits `contains_combat_forbidden_effect`, so
    // `PlayCardPowered(Concentration)` IS legal with only Tranquility in hand and draws 2 cards.
    let deck_before = state.players[0].deck.len();
    let play_conc = actions.iter().find(|a| {
        matches!(a, A::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_CONCENTRATION)
    });
    let offers_conc = play_conc.is_some();
    if let Some(play_conc) = play_conc.cloned() {
        checked(&mut state, &mut undo, &play_conc);
        if matches!(
            state.players[0].pending.active,
            Some(ActivePending::Choice(ref pc))
                if matches!(pc.resolution, ChoiceResolution::ManaSourceSelect { .. })
        ) {
            checked(&mut state, &mut undo, &A::ResolveChoice { choice_index: 0 });
        }
    }
    let drew = deck_before.saturating_sub(state.players[0].deck.len());
    assert!(
        !offers_conc && drew == 0,
        "Concentration powered must not play healing-icon card Tranquility during combat (offers_conc={offers_conc}, drew={drew})"
    );
}

#[test]
fn control_direct_regeneration_tranquility_and_tome_healing_forbidden_in_combat() {
    // 1. Regeneration, Tranquility, and Tome (with only Restoration/Rebirth in offer) are all forbidden.
    {
        let (mut state, undo) =
            setup_solo_combat(304, Hero::Arythea, &[ENEMY_DIGGERS], CombatPhase::Block);
        state.source.dice.clear();
        state.players[0].pure_mana.clear();
        push_token(&mut state, ManaColor::Green);
        state.offers.spells = vec![CardId::from(CARD_RESTORATION)];
        state.players[0].hand = vec![
            CardId::from(CARD_REGENERATION),
            CardId::from(CARD_TRANQUILITY),
            CardId::from(CARD_TOME_OF_ALL_SPELLS),
            CardId::from(CARD_MARCH),
            CardId::from(CARD_WOUND),
            CardId::from(CARD_WOUND),
        ];

        let actions = legal_actions(&state, &undo);
        assert!(
            !actions.iter().any(|a| matches!(
                a,
                A::PlayCardBasic { card_id, .. } | A::PlayCardPowered { card_id, .. }
                    if matches!(
                        card_id.as_str(),
                        CARD_REGENERATION | CARD_TRANQUILITY | CARD_TOME_OF_ALL_SPELLS
                    )
            )),
            "Direct Regeneration, Tranquility, and Tome (Restoration-only offer) must be forbidden in combat; got {actions:?}"
        );
    }

    // 2. With Cure/Disease in offer, Tome Basic (Cure = Healing) is forbidden while Tome Powered (Disease = Combat) is allowed.
    {
        let (mut state, undo) =
            setup_solo_combat(304, Hero::Arythea, &[ENEMY_DIGGERS], CombatPhase::Block);
        state.source.dice.clear();
        state.players[0].pure_mana.clear();
        state.offers.spells = vec![CardId::from(CARD_CURE)];
        state.players[0].hand = vec![
            CardId::from(CARD_TOME_OF_ALL_SPELLS),
            CardId::from(CARD_MARCH),
            CardId::from(CARD_WOUND),
        ];

        let actions = legal_actions(&state, &undo);
        assert!(
            !actions.iter().any(|a| matches!(
                a,
                A::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_TOME_OF_ALL_SPELLS
            )),
            "Tome Basic (Cure) must be forbidden in combat; got {actions:?}"
        );
    }
}

// =============================================================================
// Defect Group 2: CardBoost (`Concentration` +2 / `Will Focus` +3) omits
// `CardEffect::SongOfWindPowered` and `CardEffect::DodgeAndWeave`.
// =============================================================================

#[test]
fn bug_concentration_drops_song_of_wind_powered_move_boost() {
    let (mut state, mut undo) = setup_solo_turn(310, Hero::Arythea);
    state.source.dice.clear();
    state.players[0].pure_mana.clear();
    push_token(&mut state, ManaColor::Green);
    state.players[0].hand = vec![
        CardId::from(CARD_CONCENTRATION),
        CardId::from(CARD_SONG_OF_WIND),
    ];

    let play_conc = find_checked(&state, &undo, |a| {
        matches!(a, A::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_CONCENTRATION)
    });
    checked(&mut state, &mut undo, &play_conc);

    assert_eq!(
        state.players[0].move_points, 4,
        "Concentration (+2) boosting Song of Wind powered (Move 2) must grant Move 4, got {}",
        state.players[0].move_points
    );
}

#[test]
fn bug_will_focus_drops_song_of_wind_powered_move_boost() {
    let (mut state, mut undo) = setup_solo_turn(311, Hero::Goldyx);
    state.source.dice.clear();
    state.players[0].pure_mana.clear();
    push_token(&mut state, ManaColor::Green);
    state.players[0].hand = vec![
        CardId::from(CARD_GOLDYX_WILL_FOCUS),
        CardId::from(CARD_SONG_OF_WIND),
    ];

    let play_wf = find_checked(&state, &undo, |a| {
        matches!(a, A::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_GOLDYX_WILL_FOCUS)
    });
    checked(&mut state, &mut undo, &play_wf);

    assert_eq!(
        state.players[0].move_points, 5,
        "Will Focus (+3) boosting Song of Wind powered (Move 2) must grant Move 5, got {}",
        state.players[0].move_points
    );
}

#[test]
fn bug_concentration_drops_dodge_and_weave_powered_attack_boost_in_attack_phase() {
    let (mut state, mut undo) = setup_solo_combat_attack_after_clean_block(312, Hero::Arythea);
    state.source.dice.clear();
    state.players[0].pure_mana.clear();
    push_token(&mut state, ManaColor::Green);
    state.players[0].hand = vec![
        CardId::from(CARD_CONCENTRATION),
        CardId::from(CARD_DODGE_AND_WEAVE),
    ];

    let play_conc = find_checked(&state, &undo, |a| {
        matches!(a, A::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_CONCENTRATION)
    });
    checked(&mut state, &mut undo, &play_conc);

    assert_eq!(
        state.players[0].combat_accumulator.attack.normal, 4,
        "Concentration (+2) boosting Dodge and Weave powered in Attack phase (Attack 2) must grant Attack 4, got {}",
        state.players[0].combat_accumulator.attack.normal
    );
}

#[test]
fn bug_concentration_drops_dodge_and_weave_powered_deferred_attack_boost() {
    // Played in Block phase: reduces Diggers' Attack 3 to 0 (no wounds taken), then triggers
    // Attack phase bonus -> gets Attack 2 instead of Attack 4.
    let (mut state, mut undo) =
        setup_solo_combat(313, Hero::Arythea, &[ENEMY_DIGGERS], CombatPhase::Block);
    state.source.dice.clear();
    state.players[0].pure_mana.clear();
    push_token(&mut state, ManaColor::Green);
    state.players[0].hand = vec![
        CardId::from(CARD_CONCENTRATION),
        CardId::from(CARD_DODGE_AND_WEAVE),
    ];

    let play_conc = find_checked(&state, &undo, |a| {
        matches!(a, A::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_CONCENTRATION)
    });
    checked(&mut state, &mut undo, &play_conc);
    advance_combat_to_phase(&mut state, &mut undo, CombatPhase::Attack);
    assert!(state.combat.as_ref().unwrap().wounds_to_hand_by_player.is_empty());

    assert_eq!(
        state.players[0].combat_accumulator.attack.normal, 4,
        "Concentration (+2) boosting Dodge and Weave powered in Block phase must grant deferred Attack 4 in Attack phase, got {}",
        state.players[0].combat_accumulator.attack.normal
    );
}

#[test]
fn control_concentration_boosts_frost_bridge_power_of_crystals_and_rage() {
    // 1. Frost Bridge powered (Move 4 + lake/swamp cost 1) + Concentration (+2) = Move 6.
    {
        let (mut state, mut undo) = setup_solo_turn(310, Hero::Arythea);
        state.source.dice.clear();
        state.players[0].pure_mana.clear();
        push_token(&mut state, ManaColor::Green);
        state.players[0].hand = vec![
            CardId::from(CARD_CONCENTRATION),
            CardId::from(CARD_FROST_BRIDGE),
        ];
        let play_conc = find_checked(&state, &undo, |a| {
            matches!(a, A::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_CONCENTRATION)
        });
        checked(&mut state, &mut undo, &play_conc);
        assert_eq!(state.players[0].move_points, 6);
    }

    // 2. Power of Crystals powered (Move 4 choice) + Concentration (+2) = Move 6.
    {
        let (mut state, mut undo) = setup_solo_turn(310, Hero::Arythea);
        state.source.dice.clear();
        state.players[0].pure_mana.clear();
        push_token(&mut state, ManaColor::Green);
        state.players[0].hand = vec![
            CardId::from(CARD_CONCENTRATION),
            CardId::from(CARD_POWER_OF_CRYSTALS),
        ];
        let play_conc = find_checked(&state, &undo, |a| {
            matches!(a, A::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_CONCENTRATION)
        });
        checked(&mut state, &mut undo, &play_conc);
        checked(&mut state, &mut undo, &A::ResolveChoice { choice_index: 0 });
        assert_eq!(state.players[0].move_points, 6);
    }

    // 3. Rage powered (Attack 4) + Concentration (+2) in Attack phase = Attack 6.
    {
        let (mut state, mut undo) = setup_solo_combat_attack_after_clean_block(312, Hero::Arythea);
        state.source.dice.clear();
        state.players[0].pure_mana.clear();
        push_token(&mut state, ManaColor::Green);
        state.players[0].hand = vec![CardId::from(CARD_CONCENTRATION), CardId::from(CARD_RAGE)];
        let play_conc = find_checked(&state, &undo, |a| {
            matches!(a, A::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_CONCENTRATION)
        });
        checked(&mut state, &mut undo, &play_conc);
        assert_eq!(state.players[0].combat_accumulator.attack.normal, 6);
    }
}

// =============================================================================
// Defect Group 3: BoostTarget 1-vs-2 target parity bug on `One With the Land`
// in Combat Block phase (both pure `from_setup` and injected), plus unpayable /
// combat-forbidden target leakage in `apply_card_boost`.
// =============================================================================

#[test]
fn bug_from_setup_boost_target_prunes_one_with_the_land_in_combat_block() {
    // Pure `from_setup` legal trace (Seed 31, Braevalar, First Reconnaissance, Turn 1, ZERO injection).
    let mut state = create_solo_game(31, Hero::Braevalar);
    place_initial_tiles(&mut state);
    let mut undo = UndoStack::new();
    checked(
        &mut state,
        &mut undo,
        &A::SelectTactic {
            tactic_id: TACTIC_GREAT_START.into(),
        },
    );

    let trace = [
        A::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_MARCH),
        },
        A::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_SWIFTNESS),
        },
        A::Move {
            target: HexCoord::new(1, -1),
            cost: 3,
        },
        A::PlayCardBasic {
            hand_index: 4,
            card_id: CardId::from(CARD_SWIFTNESS),
        },
        A::Move {
            target: HexCoord::new(2, -2),
            cost: 2,
        },
        A::ChallengeRampaging {
            hex: HexCoord::new(3, -3),
        },
        A::EndCombatPhase,
        A::PlayCardPowered {
            hand_index: 2,
            card_id: CardId::from(CARD_CONCENTRATION),
            mana_color: Some(mk_types::enums::BasicManaColor::Green),
        },
    ];
    for act in &trace {
        checked(&mut state, &mut undo, act);
    }

    let owtl_opt = match &state.players[0].pending.active {
        Some(ActivePending::Choice(pc)) => match &pc.resolution {
            ChoiceResolution::BoostTarget {
                eligible_hand_indices,
            } => eligible_hand_indices
                .iter()
                .position(|&hi| state.players[0].hand[hi].as_str() == CARD_BRAEVALAR_ONE_WITH_THE_LAND)
                .expect("One With the Land is in BoostTarget eligible_hand_indices"),
            other => panic!("expected BoostTarget, got {other:?}"),
        },
        other => panic!("expected BoostTarget pending, got {other:?}"),
    };

    let actions = legal_actions(&state, &undo);
    assert!(
        actions.contains(&A::ResolveChoice {
            choice_index: owtl_opt,
        }),
        "from_setup Seed 31: One With the Land (option {owtl_opt}) must remain selectable in BoostTarget during Combat Block; legal actions: {actions:?}"
    );
}

#[test]
fn control_from_setup_boost_target_single_one_with_the_land_succeeds() {
    // Pure `from_setup` 1-variable control on the exact same Seed 31: play the other two cards
    // sideways for Block before playing Concentration so One With the Land is the sole target.
    let mut state = create_solo_game(31, Hero::Braevalar);
    place_initial_tiles(&mut state);
    let mut undo = UndoStack::new();
    checked(
        &mut state,
        &mut undo,
        &A::SelectTactic {
            tactic_id: TACTIC_GREAT_START.into(),
        },
    );

    let trace = [
        A::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_MARCH),
        },
        A::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_SWIFTNESS),
        },
        A::Move {
            target: HexCoord::new(1, -1),
            cost: 3,
        },
        A::PlayCardBasic {
            hand_index: 4,
            card_id: CardId::from(CARD_SWIFTNESS),
        },
        A::Move {
            target: HexCoord::new(2, -2),
            cost: 2,
        },
        A::ChallengeRampaging {
            hex: HexCoord::new(3, -3),
        },
        A::EndCombatPhase,
    ];
    for act in &trace {
        checked(&mut state, &mut undo, act);
    }

    // Play every card other than Concentration & One With the Land sideways for Block.
    loop {
        let maybe_sw = legal_actions(&state, &undo).into_iter().find(|a| match a {
            A::PlayCardSideways {
                card_id,
                sideways_as: SidewaysAs::Block,
                ..
            } => !matches!(
                card_id.as_str(),
                CARD_CONCENTRATION | CARD_BRAEVALAR_ONE_WITH_THE_LAND
            ),
            _ => false,
        });
        if let Some(sw) = maybe_sw {
            checked(&mut state, &mut undo, &sw);
        } else {
            break;
        }
    }
    let block_before = state.players[0].combat_accumulator.block;
    let play_conc = find_checked(&state, &undo, |a| {
        matches!(a, A::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_CONCENTRATION)
    });
    checked(&mut state, &mut undo, &play_conc);

    assert!(state.players[0].pending.active.is_none());
    assert!(
        state.players[0].combat_accumulator.block >= block_before + 4,
        "Single-target Concentration + One With the Land must auto-select and add Fire Block (before={block_before}, after={})",
        state.players[0].combat_accumulator.block
    );
    assert!(state.players[0].combat_accumulator.block_elements.fire >= 4);
}

#[test]
fn bug_boost_target_prunes_one_with_the_land_in_combat_block_when_two_targets() {
    let (mut state, mut undo) =
        setup_solo_combat(320, Hero::Braevalar, &[ENEMY_DIGGERS], CombatPhase::Block);
    let pos = state.players[0].position.unwrap();
    state.map.hexes.get_mut(&pos.key()).unwrap().terrain = Terrain::Plains;
    state.source.dice.clear();
    state.players[0].pure_mana.clear();
    push_token(&mut state, ManaColor::Green);
    state.players[0].hand = vec![
        CardId::from(CARD_CONCENTRATION),
        CardId::from(CARD_BRAEVALAR_ONE_WITH_THE_LAND),
        CardId::from(CARD_DETERMINATION),
    ];

    let play_conc = find_checked(&state, &undo, |a| {
        matches!(a, A::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_CONCENTRATION)
    });
    checked(&mut state, &mut undo, &play_conc);

    assert!(matches!(
        state.players[0].pending.active,
        Some(ActivePending::Choice(ref pc))
            if matches!(pc.resolution, ChoiceResolution::BoostTarget { .. })
    ));

    let actions = legal_actions(&state, &undo);
    assert!(
        actions.contains(&A::ResolveChoice { choice_index: 0 }),
        "One With the Land (index 0) must remain selectable in BoostTarget during Combat Block when Determination (index 1) is also in hand; legal actions: {actions:?}"
    );
}

#[test]
fn control_boost_target_single_one_with_the_land_succeeds_in_combat_block() {
    // Exact same setup as above, removing ONLY Determination -> 1 target auto-selects and works!
    let (mut state, mut undo) =
        setup_solo_combat(320, Hero::Braevalar, &[ENEMY_DIGGERS], CombatPhase::Block);
    let pos = state.players[0].position.unwrap();
    state.map.hexes.get_mut(&pos.key()).unwrap().terrain = Terrain::Plains;
    state.source.dice.clear();
    state.players[0].pure_mana.clear();
    push_token(&mut state, ManaColor::Green);
    state.players[0].hand = vec![
        CardId::from(CARD_CONCENTRATION),
        CardId::from(CARD_BRAEVALAR_ONE_WITH_THE_LAND),
    ];

    let play_conc = find_checked(&state, &undo, |a| {
        matches!(a, A::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_CONCENTRATION)
    });
    checked(&mut state, &mut undo, &play_conc);

    // Day on Plains (cost 2) + Concentration (+2) = Fire Block 4.
    assert_eq!(state.players[0].combat_accumulator.block, 4);
    assert_eq!(state.players[0].combat_accumulator.block_elements.fire, 4);
}

#[test]
fn bug_boost_target_offers_combat_forbidden_power_of_crystals() {
    let (mut state, mut undo) = setup_solo_combat_attack_after_clean_block(321, Hero::Arythea);
    state.source.dice.clear();
    state.players[0].pure_mana.clear();
    push_token(&mut state, ManaColor::Green);
    state.players[0].hand = vec![
        CardId::from(CARD_CONCENTRATION),
        CardId::from(CARD_POWER_OF_CRYSTALS),
        CardId::from(CARD_RAGE),
    ];

    let play_conc = find_checked(&state, &undo, |a| {
        matches!(a, A::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_CONCENTRATION)
    });
    checked(&mut state, &mut undo, &play_conc);

    // Power of Crystals is a Healing-icon card forbidden in combat; BoostTarget should
    // exclude it and auto-select Rage (Attack 6) instead of offering a guaranteed no-op.
    let offered_poc = matches!(
        state.players[0].pending.active,
        Some(ActivePending::Choice(ref pc))
            if matches!(pc.resolution, ChoiceResolution::BoostTarget { .. })
    ) && legal_actions(&state, &undo).contains(&A::ResolveChoice { choice_index: 0 });
    if offered_poc {
        checked(&mut state, &mut undo, &A::ResolveChoice { choice_index: 0 });
    }
    assert!(
        !offered_poc,
        "BoostTarget must not offer combat-forbidden Power of Crystals during combat (selecting it resolved as a no-op with attack={}, move={})",
        state.players[0].combat_accumulator.attack.normal,
        state.players[0].move_points
    );
}

#[test]
fn bug_boost_target_offers_unpayable_pure_magic_with_zero_mana() {
    let (mut state, mut undo) = setup_solo_turn(322, Hero::Arythea);
    state.source.dice.clear();
    state.players[0].pure_mana.clear();
    state.players[0].crystals = Default::default();
    push_token(&mut state, ManaColor::Green);
    state.players[0].hand = vec![
        CardId::from(CARD_CONCENTRATION),
        CardId::from(CARD_PURE_MAGIC),
        CardId::from(CARD_MARCH),
    ];

    let play_conc = find_checked(&state, &undo, |a| {
        matches!(a, A::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_CONCENTRATION)
    });
    checked(&mut state, &mut undo, &play_conc);

    // After spending the sole Green mana token on Concentration, Pure Magic has 0 payable mana
    // (same post-payment condition that apply_card_boost enforces for MagicTalentPowered).
    let offered_pure_magic = matches!(
        state.players[0].pending.active,
        Some(ActivePending::Choice(ref pc))
            if matches!(pc.resolution, ChoiceResolution::BoostTarget { .. })
    ) && legal_actions(&state, &undo).contains(&A::ResolveChoice { choice_index: 0 });
    if offered_pure_magic {
        checked(&mut state, &mut undo, &A::ResolveChoice { choice_index: 0 });
    }
    assert!(
        !offered_pure_magic,
        "BoostTarget must not offer unpayable Pure Magic after booster mana is spent (selecting it resolved as a no-op with move={})",
        state.players[0].move_points
    );
}

#[test]
fn control_boost_target_excludes_unpayable_magic_talent_powered() {
    // Exact same 1-Green-mana setup, swapping ONLY Pure Magic -> Magic Talent.
    let (mut state, mut undo) = setup_solo_turn(322, Hero::Arythea);
    state.source.dice.clear();
    state.players[0].pure_mana.clear();
    state.players[0].crystals = Default::default();
    state.offers.spells = vec![CardId::from(CARD_FIREBALL)];
    push_token(&mut state, ManaColor::Green);
    state.players[0].hand = vec![
        CardId::from(CARD_CONCENTRATION),
        CardId::from(CARD_MAGIC_TALENT),
        CardId::from(CARD_MARCH),
    ];

    let play_conc = find_checked(&state, &undo, |a| {
        matches!(a, A::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_CONCENTRATION)
    });
    checked(&mut state, &mut undo, &play_conc);

    // apply_card_boost excludes MagicTalentPowered -> auto-selects March -> Move 6.
    assert!(state.players[0].pending.active.is_none());
    assert_eq!(state.players[0].move_points, 6);
}

// =============================================================================
// Defect Group 4: PendingQueue custom pendings drop `movement_bonus_applied`,
// causing Tirelessness (Powered) to apply 3x on Maximal Effect + Druidic Paths
// or Stout Resolve vs 1x on March / Improvisation.
// =============================================================================

#[test]
fn bug_tirelessness_powered_triple_applies_on_maximal_effect_druidic_paths() {
    let (mut state, mut undo) = setup_solo_turn(330, Hero::Wolfhawk);
    state.source.dice.clear();
    state.players[0].pure_mana.clear();
    push_token(&mut state, ManaColor::Blue);
    state.players[0].hand = vec![
        CardId::from(CARD_WOLFHAWK_TIRELESSNESS),
        CardId::from(CARD_MAXIMAL_EFFECT),
        CardId::from(CARD_BRAEVALAR_DRUIDIC_PATHS),
    ];

    // Play Tirelessness powered: Move 4 + MovementCardBonus { amount: 1, remaining: None }.
    let play_tire = find_checked(&state, &undo, |a| {
        matches!(a, A::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_WOLFHAWK_TIRELESSNESS)
    });
    checked(&mut state, &mut undo, &play_tire);
    assert_eq!(state.players[0].move_points, 4);

    // Play Maximal Effect basic (3x) throwing away Druidic Paths (Move 2 + HexCostReduction).
    let play_me = find_checked(&state, &undo, |a| {
        matches!(a, A::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_MAXIMAL_EFFECT)
    });
    checked(&mut state, &mut undo, &play_me);
    checked(&mut state, &mut undo, &A::ResolveMaximalEffect { hand_index: 0 });

    // Resolve each of the 3 TerrainCostReduction pendings.
    for _ in 0..3 {
        let pick_hex = find_checked(&state, &undo, |a| {
            matches!(a, A::ResolveHexCostReduction { .. })
        });
        checked(&mut state, &mut undo, &pick_hex);
    }

    // Rulebook line 312 ("evaluated as playing a single effect"): Tirelessness (+1)
    // should apply ONCE (4 + 2 + 1 + 2 + 2 = 11), matching March & Improvisation controls.
    assert_eq!(
        state.players[0].move_points, 11,
        "Tirelessness powered must apply +1 once on Maximal Effect + Druidic Paths (expected 11, got {})",
        state.players[0].move_points
    );
}

#[test]
fn bug_tirelessness_powered_triple_applies_on_maximal_effect_stout_resolve() {
    let (mut state, mut undo) = setup_solo_turn(331, Hero::Wolfhawk);
    state.source.dice.clear();
    state.players[0].pure_mana.clear();
    push_token(&mut state, ManaColor::Blue);
    state.players[0].hand = vec![
        CardId::from(CARD_WOLFHAWK_TIRELESSNESS),
        CardId::from(CARD_MAXIMAL_EFFECT),
        CardId::from(CARD_STOUT_RESOLVE),
    ];

    let play_tire = find_checked(&state, &undo, |a| {
        matches!(a, A::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_WOLFHAWK_TIRELESSNESS)
    });
    checked(&mut state, &mut undo, &play_tire);
    assert_eq!(state.players[0].move_points, 4);

    let play_me = find_checked(&state, &undo, |a| {
        matches!(a, A::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_MAXIMAL_EFFECT)
    });
    checked(&mut state, &mut undo, &play_me);
    checked(&mut state, &mut undo, &A::ResolveMaximalEffect { hand_index: 0 });

    // Resolve each of the 3 DiscardForBonus pendings choosing Move 2 with 0 discards.
    for _ in 0..3 {
        checked(
            &mut state,
            &mut undo,
            &A::ResolveDiscardForBonus {
                choice_index: 0,
                discard_count: 0,
            },
        );
    }

    assert_eq!(
        state.players[0].move_points, 11,
        "Tirelessness powered must apply +1 once on Maximal Effect + Stout Resolve (expected 11, got {})",
        state.players[0].move_points
    );
}

#[test]
fn control_tirelessness_powered_applies_once_on_maximal_effect_march_and_improvisation() {
    // Control 1: Maximal Effect basic + March -> 4 + (2+1) + 2 + 2 = 11.
    {
        let (mut state, mut undo) = setup_solo_turn(330, Hero::Wolfhawk);
        state.source.dice.clear();
        state.players[0].pure_mana.clear();
        push_token(&mut state, ManaColor::Blue);
        state.players[0].hand = vec![
            CardId::from(CARD_WOLFHAWK_TIRELESSNESS),
            CardId::from(CARD_MAXIMAL_EFFECT),
            CardId::from(CARD_MARCH),
        ];
        let play_tire = find_checked(&state, &undo, |a| {
            matches!(a, A::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_WOLFHAWK_TIRELESSNESS)
        });
        checked(&mut state, &mut undo, &play_tire);
        let play_me = find_checked(&state, &undo, |a| {
            matches!(a, A::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_MAXIMAL_EFFECT)
        });
        checked(&mut state, &mut undo, &play_me);
        checked(&mut state, &mut undo, &A::ResolveMaximalEffect { hand_index: 0 });
        assert_eq!(state.players[0].move_points, 11);
    }

    // Control 2: Maximal Effect basic + Improvisation (pauses on PendingChoice DiscardThenContinue)
    // preserves `movement_bonus_applied` across all 3 copies -> 4 + (3+1) + 3 + 3 = 14.
    {
        let (mut state, mut undo) = setup_solo_turn(330, Hero::Wolfhawk);
        state.source.dice.clear();
        state.players[0].pure_mana.clear();
        push_token(&mut state, ManaColor::Blue);
        state.players[0].hand = vec![
            CardId::from(CARD_WOLFHAWK_TIRELESSNESS),
            CardId::from(CARD_MAXIMAL_EFFECT),
            CardId::from(CARD_IMPROVISATION),
            CardId::from(CARD_RAGE),
            CardId::from(CARD_STAMINA),
            CardId::from(CARD_SWIFTNESS),
            CardId::from(CARD_DETERMINATION),
        ];
        let play_tire = find_checked(&state, &undo, |a| {
            matches!(a, A::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_WOLFHAWK_TIRELESSNESS)
        });
        checked(&mut state, &mut undo, &play_tire);
        let play_me = find_checked(&state, &undo, |a| {
            matches!(a, A::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_MAXIMAL_EFFECT)
        });
        checked(&mut state, &mut undo, &play_me);
        let imp_idx = state.players[0]
            .hand
            .iter()
            .position(|c| c.as_str() == CARD_IMPROVISATION)
            .unwrap();
        checked(
            &mut state,
            &mut undo,
            &A::ResolveMaximalEffect {
                hand_index: imp_idx,
            },
        );
        // Each copy pauses on DiscardThenContinue (pick card 0) then Choice (pick Move 3 = index 0).
        let mut choice_steps = 0;
        while state.players[0].pending.has_active() {
            checked(&mut state, &mut undo, &A::ResolveChoice { choice_index: 0 });
            choice_steps += 1;
            assert!(choice_steps <= 10, "unexpected infinite pending loop");
        }
        assert!(state.players[0].pending.active.is_none());
        assert_eq!(state.players[0].move_points, 14);
    }
}

// =============================================================================
// Clean Controls: Circlet of Proficiency (Basic) multi-step skills, Mysterious Box
// outer GainFame(1) across nested custom pendings, and Maximal Effect + dual-color
// Decompose / Training.
// =============================================================================

#[test]
fn control_circlet_basic_borrowed_multistep_skills_execute_twice() {
    // 1. Krang's Curse (2 enemies, multi-step CurseTarget -> CurseMode) executes TWICE.
    {
        let (mut state, mut undo) = setup_solo_combat(
            340,
            Hero::Arythea,
            &[ENEMY_DIGGERS, ENEMY_PROWLERS],
            CombatPhase::Block,
        );
        state.offers.common_skills = vec![SkillId::from(SKILL_KRANG_CURSE)];
        state.players[0].hand = vec![CardId::from(CARD_CIRCLET_OF_PROFICIENCY)];

        checked(
            &mut state,
            &mut undo,
            &A::PlayCardBasic {
                hand_index: 0,
                card_id: CardId::from(CARD_CIRCLET_OF_PROFICIENCY),
            },
        );
        checked(
            &mut state,
            &mut undo,
            &A::ResolveCircletOfProficiency { selection_index: 0 },
        );
        checked(&mut state, &mut undo, &A::ResolveChoice { choice_index: 0 });
        checked(&mut state, &mut undo, &A::ResolveChoice { choice_index: 0 });
        assert!(matches!(
            state.players[0].pending.active,
            Some(ActivePending::Choice(ref pc))
                if matches!(pc.resolution, ChoiceResolution::CurseTarget { .. })
        ));
        checked(&mut state, &mut undo, &A::ResolveChoice { choice_index: 1 });
        checked(&mut state, &mut undo, &A::ResolveChoice { choice_index: 1 });
        assert!(state.players[0].pending.active.is_none());
        let curse_mods = state
            .active_modifiers
            .iter()
            .filter(|m| matches!(m.effect, ModifierEffect::EnemyStat { .. }))
            .count();
        assert_eq!(curse_mods, 2, "Borrowed Curse must apply 2 EnemyStat modifiers");
    }

    // 2. Braevalar's Forked Lightning (2 enemies) executes TWICE.
    {
        let (mut state, mut undo) = setup_solo_combat(
            341,
            Hero::Arythea,
            &[ENEMY_DIGGERS, ENEMY_PROWLERS],
            CombatPhase::RangedSiege,
        );
        state.offers.common_skills = vec![SkillId::from(SKILL_BRAEVALAR_FORKED_LIGHTNING)];
        state.players[0].hand = vec![CardId::from(CARD_CIRCLET_OF_PROFICIENCY)];

        checked(
            &mut state,
            &mut undo,
            &A::PlayCardBasic {
                hand_index: 0,
                card_id: CardId::from(CARD_CIRCLET_OF_PROFICIENCY),
            },
        );
        checked(
            &mut state,
            &mut undo,
            &A::ResolveCircletOfProficiency { selection_index: 0 },
        );
        checked(&mut state, &mut undo, &A::ResolveChoice { choice_index: 0 });
        checked(&mut state, &mut undo, &A::ResolveChoice { choice_index: 1 });
        assert!(matches!(
            state.players[0].pending.active,
            Some(ActivePending::Choice(ref pc))
                if matches!(pc.resolution, ChoiceResolution::ForkedLightningTarget { .. })
        ));
        checked(&mut state, &mut undo, &A::ResolveChoice { choice_index: 0 });
        checked(&mut state, &mut undo, &A::ResolveChoice { choice_index: 0 });
        assert!(state.players[0].pending.active.is_none());
        let total_ranged: u32 = state
            .combat
            .as_ref()
            .unwrap()
            .per_enemy_attack
            .values()
            .map(|a| a.ranged)
            .sum();
        assert_eq!(total_ranged, 3, "Borrowed Forked Lightning must hit 1 + 2 = 3 times");
    }

    // 3. Wolfhawk's Dueling (2 enemies, Block phase) executes TWICE (Block 2 + 2 DuelingTargets).
    {
        let (mut state, mut undo) = setup_solo_combat(
            342,
            Hero::Arythea,
            &[ENEMY_DIGGERS, ENEMY_PROWLERS],
            CombatPhase::Block,
        );
        state.offers.common_skills = vec![SkillId::from(SKILL_WOLFHAWK_DUELING)];
        state.players[0].hand = vec![CardId::from(CARD_CIRCLET_OF_PROFICIENCY)];

        checked(
            &mut state,
            &mut undo,
            &A::PlayCardBasic {
                hand_index: 0,
                card_id: CardId::from(CARD_CIRCLET_OF_PROFICIENCY),
            },
        );
        checked(
            &mut state,
            &mut undo,
            &A::ResolveCircletOfProficiency { selection_index: 0 },
        );
        checked(&mut state, &mut undo, &A::ResolveChoice { choice_index: 0 });
        checked(&mut state, &mut undo, &A::ResolveChoice { choice_index: 1 });
        assert!(state.players[0].pending.active.is_none());
        assert_eq!(state.players[0].combat_accumulator.block, 2);
        let dueling_mods = state
            .active_modifiers
            .iter()
            .filter(|m| matches!(m.effect, ModifierEffect::DuelingTarget { .. }))
            .count();
        assert_eq!(dueling_mods, 2);
    }

    // 4. Tovak's I Feel No Pain (2 Wounds in hand: 2-option choice then 1-option auto) executes TWICE.
    {
        let (mut state, mut undo) = setup_solo_turn(343, Hero::Arythea);
        state.offers.common_skills = vec![SkillId::from(SKILL_TOVAK_I_FEEL_NO_PAIN)];
        state.players[0].hand = vec![
            CardId::from(CARD_CIRCLET_OF_PROFICIENCY),
            CardId::from(CARD_WOUND),
            CardId::from(CARD_WOUND),
        ];
        let deck_before = state.players[0].deck.len();

        checked(
            &mut state,
            &mut undo,
            &A::PlayCardBasic {
                hand_index: 0,
                card_id: CardId::from(CARD_CIRCLET_OF_PROFICIENCY),
            },
        );
        checked(
            &mut state,
            &mut undo,
            &A::ResolveCircletOfProficiency { selection_index: 0 },
        );
        checked(&mut state, &mut undo, &A::ResolveChoice { choice_index: 0 });
        assert!(state.players[0].pending.active.is_none());
        assert_eq!(hand_wounds(&state), 0);
        assert_eq!(deck_before - state.players[0].deck.len(), 2);
    }

    // 5. Arythea's Invocation (borrowed from common pool) runs 1st use + grants BorrowedInvocationCharge for 2nd.
    {
        let (mut state, mut undo) = setup_solo_turn(344, Hero::Tovak);
        state.source.dice.clear();
        state.players[0].pure_mana.clear();
        state.offers.common_skills = vec![SkillId::from(SKILL_ARYTHEA_INVOCATION)];
        state.players[0].hand = vec![
            CardId::from(CARD_CIRCLET_OF_PROFICIENCY),
            CardId::from(CARD_MARCH),
            CardId::from(CARD_STAMINA),
            CardId::from(CARD_MARCH),
        ];

        checked(
            &mut state,
            &mut undo,
            &A::PlayCardBasic {
                hand_index: 0,
                card_id: CardId::from(CARD_CIRCLET_OF_PROFICIENCY),
            },
        );
        checked(
            &mut state,
            &mut undo,
            &A::ResolveCircletOfProficiency { selection_index: 0 },
        );
        let green_opt_idx = match &state.players[0].pending.active {
            Some(ActivePending::Choice(pc)) => match &pc.resolution {
                ChoiceResolution::InvocationDiscard { options } => options
                    .iter()
                    .position(|o| o.mana_color == ManaColor::Green)
                    .expect("Green Invocation option"),
                other => panic!("expected InvocationDiscard, got {other:?}"),
            },
            other => panic!("expected InvocationDiscard pending, got {other:?}"),
        };
        checked(
            &mut state,
            &mut undo,
            &A::ResolveChoice {
                choice_index: green_opt_idx,
            },
        );
        let play_march_pow = find_checked(&state, &undo, |a| {
            matches!(a, A::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_MARCH)
        });
        checked(&mut state, &mut undo, &play_march_pow);
        assert_eq!(state.players[0].move_points, 4);
        assert!(state
            .active_modifiers
            .iter()
            .any(|m| matches!(m.effect, ModifierEffect::BorrowedInvocationCharge)));
    }

    // 6. Krang's Master of Chaos (borrowed via Circlet) resolves 2 consecutive clockwise steps cleanly.
    {
        let (mut state, mut undo) = setup_solo_turn(345, Hero::Arythea);
        state.offers.common_skills = vec![SkillId::from(SKILL_KRANG_MASTER_OF_CHAOS)];
        state.players[0].hand = vec![CardId::from(CARD_CIRCLET_OF_PROFICIENCY)];

        checked(
            &mut state,
            &mut undo,
            &A::PlayCardBasic {
                hand_index: 0,
                card_id: CardId::from(CARD_CIRCLET_OF_PROFICIENCY),
            },
        );
        checked(
            &mut state,
            &mut undo,
            &A::ResolveCircletOfProficiency { selection_index: 0 },
        );
        if state.players[0].pending.has_active() {
            let act = find_checked(&state, &undo, |a| matches!(a, A::ResolveChoice { .. }));
            checked(&mut state, &mut undo, &act);
        }
        assert!(state.players[0].pending.active.is_none());
    }
}

#[test]
fn control_mysterious_box_fame_continuation_survives_nested_custom_pendings() {
    // 1. Mysterious Box -> Tome of All Spells -> Mana Claim (2 dice -> DieSelect -> ModeSelect) -> +1 Fame.
    {
        let (mut state, mut undo) = setup_solo_turn(350, Hero::Arythea);
        state.decks.artifact_deck = vec![CardId::from(CARD_TOME_OF_ALL_SPELLS)];
        state.offers.spells = vec![CardId::from(CARD_MANA_CLAIM)];
        state.source.dice = vec![
            SourceDie {
                id: SourceDieId::from("d0"),
                color: ManaColor::Red,
                is_depleted: false,
                taken_by_player_id: None,
            },
            SourceDie {
                id: SourceDieId::from("d1"),
                color: ManaColor::Blue,
                is_depleted: false,
                taken_by_player_id: None,
            },
        ];
        state.players[0].hand = vec![CardId::from(CARD_MYSTERIOUS_BOX), CardId::from(CARD_STAMINA)];
        let fame_before = state.players[0].fame;

        checked(
            &mut state,
            &mut undo,
            &A::PlayCardBasic {
                hand_index: 0,
                card_id: CardId::from(CARD_MYSTERIOUS_BOX),
            },
        );
        checked(&mut state, &mut undo, &A::ResolveChoice { choice_index: 0 });
        checked(
            &mut state,
            &mut undo,
            &A::ResolveTomeOfAllSpells { selection_index: 0 },
        );
        checked(
            &mut state,
            &mut undo,
            &A::ResolveTomeOfAllSpells { selection_index: 0 },
        );
        checked(&mut state, &mut undo, &A::ResolveChoice { choice_index: 0 });
        checked(&mut state, &mut undo, &A::ResolveChoice { choice_index: 0 });
        assert!(state.players[0].pending.active.is_none());
        assert_eq!(state.players[0].fame, fame_before + 1);
    }

    // 2. Mysterious Box -> Tome of All Spells (Powered) -> Trance/Meditation (SelectCards -> PlaceCards) -> +1 Fame.
    {
        let (mut state, mut undo) = setup_solo_turn(351, Hero::Arythea);
        state.decks.artifact_deck = vec![CardId::from(CARD_TOME_OF_ALL_SPELLS)];
        state.offers.spells = vec![CardId::from(CARD_MEDITATION)];
        state.players[0].hand = vec![CardId::from(CARD_MYSTERIOUS_BOX), CardId::from(CARD_MARCH)];
        state.players[0].discard = vec![
            CardId::from(CARD_RAGE),
            CardId::from(CARD_SWIFTNESS),
            CardId::from(CARD_DETERMINATION),
        ];
        let fame_before = state.players[0].fame;

        checked(
            &mut state,
            &mut undo,
            &A::PlayCardBasic {
                hand_index: 0,
                card_id: CardId::from(CARD_MYSTERIOUS_BOX),
            },
        );
        checked(&mut state, &mut undo, &A::ResolveChoice { choice_index: 1 });
        checked(
            &mut state,
            &mut undo,
            &A::ResolveTomeOfAllSpells { selection_index: 0 },
        );
        checked(
            &mut state,
            &mut undo,
            &A::ResolveTomeOfAllSpells { selection_index: 0 },
        );
        checked(
            &mut state,
            &mut undo,
            &A::ResolveMeditation {
                selection_index: 0,
                place_on_top: None,
            },
        );
        checked(
            &mut state,
            &mut undo,
            &A::ResolveMeditation {
                selection_index: 1,
                place_on_top: None,
            },
        );
        checked(
            &mut state,
            &mut undo,
            &A::ResolveMeditation {
                selection_index: 0,
                place_on_top: Some(true),
            },
        );
        assert!(state.players[0].pending.active.is_none());
        assert_eq!(state.players[0].fame, fame_before + 1);
    }

    // 3. Mysterious Box -> Circlet of Proficiency (Basic) -> Krang's Curse (2 enemies) -> 2x Curse + 1 Fame.
    {
        let (mut state, mut undo) = setup_solo_combat(
            352,
            Hero::Arythea,
            &[ENEMY_DIGGERS, ENEMY_PROWLERS],
            CombatPhase::Block,
        );
        state.decks.artifact_deck = vec![CardId::from(CARD_CIRCLET_OF_PROFICIENCY)];
        state.offers.common_skills = vec![SkillId::from(SKILL_KRANG_CURSE)];
        state.players[0].hand = vec![CardId::from(CARD_MYSTERIOUS_BOX)];
        let fame_before = state.players[0].fame;

        checked(
            &mut state,
            &mut undo,
            &A::PlayCardBasic {
                hand_index: 0,
                card_id: CardId::from(CARD_MYSTERIOUS_BOX),
            },
        );
        checked(&mut state, &mut undo, &A::ResolveChoice { choice_index: 0 });
        checked(
            &mut state,
            &mut undo,
            &A::ResolveCircletOfProficiency { selection_index: 0 },
        );
        checked(&mut state, &mut undo, &A::ResolveChoice { choice_index: 0 });
        checked(&mut state, &mut undo, &A::ResolveChoice { choice_index: 0 });
        checked(&mut state, &mut undo, &A::ResolveChoice { choice_index: 1 });
        checked(&mut state, &mut undo, &A::ResolveChoice { choice_index: 1 });
        assert!(state.players[0].pending.active.is_none());
        assert_eq!(state.players[0].fame, fame_before + 1);
    }

    // 4. Mysterious Box -> Druidic Staff (Basic) -> discard White card -> FlightDestination -> +1 Fame.
    {
        let (mut state, mut undo) = setup_solo_turn(353, Hero::Arythea);
        state.decks.artifact_deck = vec![CardId::from(CARD_DRUIDIC_STAFF)];
        state.players[0].hand = vec![CardId::from(CARD_MYSTERIOUS_BOX), CardId::from(CARD_SWIFTNESS)];
        let fame_before = state.players[0].fame;

        checked(
            &mut state,
            &mut undo,
            &A::PlayCardBasic {
                hand_index: 0,
                card_id: CardId::from(CARD_MYSTERIOUS_BOX),
            },
        );
        checked(&mut state, &mut undo, &A::ResolveChoice { choice_index: 0 });
        checked(&mut state, &mut undo, &A::ResolveChoice { choice_index: 0 });
        if state.players[0].pending.has_active() {
            checked(&mut state, &mut undo, &A::ResolveChoice { choice_index: 0 });
        }
        assert!(state.players[0].pending.active.is_none());
        assert_eq!(state.players[0].fame, fame_before + 1);
    }

    // 5. Mysterious Box -> Banner of Command (Powered) -> FreeRecruitDisband -> FreeRecruitTarget -> +3 Fame (2 + 1).
    {
        let (mut state, mut undo) = setup_solo_turn(354, Hero::Arythea);
        state.decks.artifact_deck = vec![CardId::from(CARD_BANNER_OF_COMMAND)];
        state.players[0].units.clear();
        state.players[0]
            .units
            .push(make_unit("u_peasants", UNIT_PEASANTS, 1));
        state.offers.units = vec![
            UnitId::from(UNIT_FORESTERS),
            UnitId::from(UNIT_GUARDIAN_GOLEMS),
        ];
        state.players[0].hand = vec![CardId::from(CARD_MYSTERIOUS_BOX)];
        let fame_before = state.players[0].fame;

        checked(
            &mut state,
            &mut undo,
            &A::PlayCardBasic {
                hand_index: 0,
                card_id: CardId::from(CARD_MYSTERIOUS_BOX),
            },
        );
        checked(&mut state, &mut undo, &A::ResolveChoice { choice_index: 1 });
        checked(&mut state, &mut undo, &A::ResolveChoice { choice_index: 0 });
        checked(&mut state, &mut undo, &A::ResolveChoice { choice_index: 0 });
        assert!(state.players[0].pending.active.is_none());
        assert_eq!(state.players[0].fame, fame_before + 3);
    }
}

#[test]
fn control_maximal_effect_copies_survive_dual_color_decompose_and_training() {
    // 1. Maximal Effect Basic (3x) -> Decompose on dual-color Chilling Stare -> pauses on 2-color Choice -> resumes copies 2 & 3.
    {
        let (mut state, mut undo) = setup_solo_turn(360, Hero::Arythea);
        state.players[0].crystals = Default::default();
        state.players[0].hand = vec![
            CardId::from(CARD_MAXIMAL_EFFECT),
            CardId::from(CARD_DECOMPOSE),
            CardId::from(CARD_CHILLING_STARE),
            CardId::from(CARD_RAGE),
            CardId::from(CARD_MARCH),
        ];

        let play_me = find_checked(&state, &undo, |a| {
            matches!(a, A::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_MAXIMAL_EFFECT)
        });
        checked(&mut state, &mut undo, &play_me);
        let dec_idx = state.players[0]
            .hand
            .iter()
            .position(|c| c.as_str() == CARD_DECOMPOSE)
            .unwrap();
        checked(
            &mut state,
            &mut undo,
            &A::ResolveMaximalEffect { hand_index: dec_idx },
        );
        // Copy #1: Decompose Chilling Stare (Blue/White dual-color) -> pauses for 2-color Choice.
        checked(&mut state, &mut undo, &A::ResolveDecompose { hand_index: 0 });
        checked(&mut state, &mut undo, &A::ResolveChoice { choice_index: 0 });
        // Copy #2: Decompose Rage (Red x2).
        checked(&mut state, &mut undo, &A::ResolveDecompose { hand_index: 0 });
        // Copy #3: Decompose March (Green x2).
        checked(&mut state, &mut undo, &A::ResolveDecompose { hand_index: 0 });

        assert!(state.players[0].pending.active.is_none());
        assert_eq!(state.players[0].crystals.blue, 2);
        assert_eq!(state.players[0].crystals.red, 2);
        assert_eq!(state.players[0].crystals.green, 2);
    }

    // 2. Maximal Effect Powered (2x) -> Training with 2 matching offer AAs -> SelectCard -> SelectFromOffer -> resumes copy 2.
    {
        let (mut state, mut undo) = setup_solo_turn(361, Hero::Arythea);
        state.source.dice.clear();
        state.players[0].pure_mana.clear();
        push_token(&mut state, ManaColor::Red);
        state.decks.advanced_action_deck.clear();
        state.offers.advanced_actions = vec![
            CardId::from(CARD_FIRE_BOLT),
            CardId::from(CARD_BLOOD_OF_ANCIENTS),
            CardId::from(CARD_FROST_BRIDGE),
        ];
        state.players[0].hand = vec![
            CardId::from(CARD_MAXIMAL_EFFECT),
            CardId::from(CARD_TRAINING),
            CardId::from(CARD_RAGE),
            CardId::from(CARD_STAMINA),
        ];

        let play_me = find_checked(&state, &undo, |a| {
            matches!(a, A::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_MAXIMAL_EFFECT)
        });
        checked(&mut state, &mut undo, &play_me);
        let tr_idx = state.players[0]
            .hand
            .iter()
            .position(|c| c.as_str() == CARD_TRAINING)
            .unwrap();
        checked(
            &mut state,
            &mut undo,
            &A::ResolveMaximalEffect { hand_index: tr_idx },
        );
        // Copy #1: Throw Rage (Red) -> SelectFromOffer (2 Red AAs) -> pick Fire Bolt (index 0) to hand.
        let rage_idx = state.players[0]
            .hand
            .iter()
            .position(|c| c.as_str() == CARD_RAGE)
            .unwrap();
        checked(
            &mut state,
            &mut undo,
            &A::ResolveTraining {
                selection_index: rage_idx,
            },
        );
        checked(
            &mut state,
            &mut undo,
            &A::ResolveTraining { selection_index: 0 },
        );
        // Copy #2: Must resume Training pending! Throw Stamina (Blue) -> auto-gains Frost Bridge to hand.
        assert!(matches!(
            state.players[0].pending.active,
            Some(ActivePending::Training(_))
        ));
        let stamina_idx = state.players[0]
            .hand
            .iter()
            .position(|c| c.as_str() == CARD_STAMINA)
            .unwrap();
        checked(
            &mut state,
            &mut undo,
            &A::ResolveTraining {
                selection_index: stamina_idx,
            },
        );
        assert!(state.players[0].pending.active.is_none());
        assert!(state.players[0].hand.contains(&CardId::from(CARD_FIRE_BOLT)));
        assert!(state.players[0].hand.contains(&CardId::from(CARD_FROST_BRIDGE)));
    }
}
