//! Behavioral tests for UE dual-color card identity (#1780).

use mk_data::cards::{
    action_card_colors, action_cards_match_for_upgrade, card_colors, card_has_color,
    CARD_BLOOD_OF_ANCIENTS, CARD_BOOK_OF_WISDOM, CARD_CHILL, CARD_CHILLING_STARE, CARD_DECOMPOSE,
    CARD_DRUIDIC_STAFF, CARD_EXPLOSIVE_BOLT, CARD_FIREBALL, CARD_MAGIC_TALENT, CARD_MARCH,
    CARD_MIND_READ, CARD_MIST_FORM, CARD_OFFERING, CARD_POWER_OF_CRYSTALS, CARD_PROMISE, CARD_RAGE,
    CARD_RESTORATION, CARD_RITUAL_ATTACK, CARD_RUBY_RING, CARD_RUSH_OF_ADRENALINE, CARD_STAMINA,
    CARD_TOME_OF_ALL_SPELLS, CARD_TRAINING, CARD_WOUND,
};
use mk_data::enemies::ENEMY_PROWLERS;
use mk_engine::{
    action_pipeline::apply_legal_action,
    dummy_player::precompute_dummy_turns,
    effect_queue::{resolve_pending_choice, DrainResult, EffectQueue},
    legal_actions::enumerate_legal_actions_with_undo,
    setup::{create_solo_game, create_two_player_game},
    undo::UndoStack,
    volkare::reroll_volkare_matching_source_die_for_colors,
};
use mk_types::{
    effect::CardEffect,
    enums::{BasicManaColor, CombatPhase, Hero, ManaColor, RoundPhase, TimeOfDay},
    ids::{CardId, CombatInstanceId, EnemyId, SourceDieId},
    legal_action::LegalAction,
    pending::{ActivePending, ChoiceResolution},
    state::{CombatEnemy, CombatState, GameState, ManaToken, ManaTokenSource, SourceDie},
};

const ENEMY_INST_0: &str = "enemy_0";
const DIE_GOLD: &str = "die_gold";
const DIE_BLUE: &str = "die_blue";

fn solo_state(hand: &[&str]) -> GameState {
    let mut state = create_solo_game(42, Hero::Arythea);
    state.round_phase = RoundPhase::PlayerTurns;
    state.source.dice.clear();
    state.players[0].hand = hand.iter().map(|id| CardId::from(*id)).collect();
    state
}

fn give_token(state: &mut GameState, player_idx: usize, color: ManaColor) {
    state.players[player_idx].pure_mana.push(ManaToken {
        color,
        source: ManaTokenSource::Effect,
        cannot_power_spells: false,
    });
}

fn enter_pve_attack(state: &mut GameState) {
    state.combat = Some(Box::new(CombatState {
        phase: CombatPhase::Attack,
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

fn apply_action(state: &mut GameState, undo: &mut UndoStack, player_idx: usize, action: LegalAction) {
    let legal = enumerate_legal_actions_with_undo(state, player_idx, undo);
    assert!(
        legal.actions.contains(&action),
        "expected {action:?} in {:?}",
        legal.actions
    );
    apply_legal_action(state, undo, player_idx, &action, legal.epoch).unwrap();
}

#[test]
fn card_color_helpers_cover_actions_spells_artifacts_wounds_and_dual_color_aas() {
    assert_eq!(
        card_colors(CARD_POWER_OF_CRYSTALS).as_slice(),
        &[BasicManaColor::Green, BasicManaColor::Blue]
    );
    assert_eq!(
        card_colors(CARD_EXPLOSIVE_BOLT).as_slice(),
        &[BasicManaColor::Red, BasicManaColor::White]
    );
    assert_eq!(
        card_colors(CARD_RUSH_OF_ADRENALINE).as_slice(),
        &[BasicManaColor::Red, BasicManaColor::Green]
    );
    assert_eq!(
        card_colors(CARD_CHILLING_STARE).as_slice(),
        &[BasicManaColor::Blue, BasicManaColor::White]
    );
    assert!(card_has_color(CARD_EXPLOSIVE_BOLT, BasicManaColor::White));
    assert!(card_has_color(CARD_EXPLOSIVE_BOLT, BasicManaColor::Red));
    assert!(!card_has_color(CARD_EXPLOSIVE_BOLT, BasicManaColor::Green));

    assert_eq!(action_card_colors(CARD_CHILL).as_slice(), &[]);
    assert_eq!(card_colors(CARD_CHILL).as_slice(), &[BasicManaColor::Blue]);
    assert_eq!(card_colors(CARD_WOUND).as_slice(), &[]);
    assert_eq!(card_colors(CARD_RUBY_RING).as_slice(), &[]);
    assert!(!card_has_color(CARD_RUBY_RING, BasicManaColor::Red));
}

#[test]
fn action_upgrades_match_both_colors_of_dual_color_aas() {
    assert!(action_cards_match_for_upgrade(
        CARD_EXPLOSIVE_BOLT,
        CARD_PROMISE
    ));
    assert!(action_cards_match_for_upgrade(
        CARD_POWER_OF_CRYSTALS,
        CARD_STAMINA
    ));
    assert!(action_cards_match_for_upgrade(
        CARD_RUSH_OF_ADRENALINE,
        CARD_MARCH
    ));
    assert!(action_cards_match_for_upgrade(
        CARD_CHILLING_STARE,
        CARD_PROMISE
    ));
}

#[test]
fn blood_of_ancients_basic_matches_dual_color_offer_on_both_colors() {
    for mana_color in [ManaColor::White, ManaColor::Red] {
        let mut state = solo_state(&[CARD_BLOOD_OF_ANCIENTS]);
        state.offers.advanced_actions = vec![CardId::from(CARD_EXPLOSIVE_BOLT)];
        state.decks.advanced_action_deck = vec![CardId::from(CARD_TRAINING)];
        give_token(&mut state, 0, mana_color);

        let mut undo = UndoStack::new();
        apply_action(
            &mut state,
            &mut undo,
            0,
            LegalAction::PlayCardBasic {
                hand_index: 0,
                card_id: CardId::from(CARD_BLOOD_OF_ANCIENTS),
            },
        );

        assert!(
            state.players[0]
                .hand
                .contains(&CardId::from(CARD_EXPLOSIVE_BOLT)),
            "Blood of Ancients basic with {mana_color:?} mana must gain Explosive Bolt"
        );
        assert!(
            !state
                .offers
                .advanced_actions
                .contains(&CardId::from(CARD_EXPLOSIVE_BOLT))
        );
    }
}

#[test]
fn decompose_powered_with_dual_color_offers_two_three_crystal_choices() {
    // Power of Crystals is Green (index 0) / Blue (index 1).
    let expected_crystals = [
        (0, (1, 1, 0, 1)), // chose Green -> Red=1, Blue=1, Green=0, White=1
        (1, (1, 0, 1, 1)), // chose Blue  -> Red=1, Blue=0, Green=1, White=1
    ];
    for (choice_idx, (red, blue, green, white)) in expected_crystals {
        let mut state = solo_state(&[CARD_DECOMPOSE, CARD_POWER_OF_CRYSTALS]);
        give_token(&mut state, 0, ManaColor::Red);

        let mut undo = UndoStack::new();
        apply_action(
            &mut state,
            &mut undo,
            0,
            LegalAction::PlayCardPowered {
                hand_index: 0,
                card_id: CardId::from(CARD_DECOMPOSE),
                mana_color: Some(BasicManaColor::Red),
            },
        );
        apply_action(
            &mut state,
            &mut undo,
            0,
            LegalAction::ResolveDecompose { hand_index: 0 },
        );

        let Some(ActivePending::Choice(choice)) = state.players[0].pending.active.as_ref() else {
            panic!("expected 2-option crystal choice after decomposing dual-color card");
        };
        assert_eq!(choice.options.len(), 2);

        resolve_pending_choice(&mut state, 0, choice_idx).unwrap();
        let c = &state.players[0].crystals;
        assert_eq!((c.red, c.blue, c.green, c.white), (red, blue, green, white));
    }
}

#[test]
fn decompose_basic_with_dual_color_grants_two_crystals_of_chosen_color() {
    let mut state = solo_state(&[CARD_DECOMPOSE, CARD_POWER_OF_CRYSTALS]);
    let mut undo = UndoStack::new();
    apply_action(
        &mut state,
        &mut undo,
        0,
        LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_DECOMPOSE),
        },
    );
    apply_action(
        &mut state,
        &mut undo,
        0,
        LegalAction::ResolveDecompose { hand_index: 0 },
    );

    // Choose Blue (index 1).
    resolve_pending_choice(&mut state, 0, 1).unwrap();
    assert_eq!(state.players[0].crystals.blue, 2);
    assert_eq!(state.players[0].crystals.green, 0);
}

#[test]
fn ritual_attack_with_only_dual_color_card_presents_two_attack_choices() {
    let mut state = solo_state(&[CARD_RITUAL_ATTACK, CARD_EXPLOSIVE_BOLT]);
    enter_pve_attack(&mut state);

    let mut undo = UndoStack::new();
    apply_action(
        &mut state,
        &mut undo,
        0,
        LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_RITUAL_ATTACK),
        },
    );

    assert_eq!(
        state.players[0].removed_cards,
        vec![CardId::from(CARD_EXPLOSIVE_BOLT)],
        "Explosive Bolt must be thrown away exactly once"
    );
    let Some(ActivePending::Choice(choice)) = state.players[0].pending.active.as_ref() else {
        panic!("expected 2-option attack choice for Explosive Bolt (Red/White)");
    };
    assert_eq!(choice.options.len(), 2);
    assert!(matches!(choice.resolution, ChoiceResolution::Standard));

    // Option 1 is White -> Ranged Attack 3.
    resolve_pending_choice(&mut state, 0, 1).unwrap();
    assert_eq!(state.players[0].combat_accumulator.attack.ranged, 3);
    assert_eq!(state.players[0].combat_accumulator.attack.normal, 0);
}

#[test]
fn ritual_attack_powered_with_dual_color_card_offers_fire_melee_or_ranged() {
    let mut state = solo_state(&[CARD_RITUAL_ATTACK, CARD_EXPLOSIVE_BOLT]);
    enter_pve_attack(&mut state);
    give_token(&mut state, 0, ManaColor::Red);

    let mut undo = UndoStack::new();
    apply_action(
        &mut state,
        &mut undo,
        0,
        LegalAction::PlayCardPowered {
            hand_index: 0,
            card_id: CardId::from(CARD_RITUAL_ATTACK),
            mana_color: Some(BasicManaColor::Red),
        },
    );

    let Some(ActivePending::Choice(choice)) = state.players[0].pending.active.as_ref() else {
        panic!("expected 2-option powered attack choice for Explosive Bolt");
    };
    assert_eq!(choice.options.len(), 2);

    // Option 1 is White -> Ranged Fire Attack 4.
    resolve_pending_choice(&mut state, 0, 1).unwrap();
    assert_eq!(state.players[0].combat_accumulator.attack.ranged, 4);
    assert_eq!(state.players[0].combat_accumulator.attack.ranged_elements.fire, 4);
}

#[test]
fn magic_talent_basic_matches_and_casts_secondary_color_spell_in_offer() {
    // Hand: Magic Talent + Power of Crystals (Green/Blue).
    // Spells offer: ONLY Chill (Blue).
    let mut state = solo_state(&[CARD_MAGIC_TALENT, CARD_POWER_OF_CRYSTALS]);
    state.offers.spells = vec![CardId::from(CARD_CHILL)];
    enter_pve_attack(&mut state);
    give_token(&mut state, 0, ManaColor::Blue);

    let mut undo = UndoStack::new();
    apply_action(
        &mut state,
        &mut undo,
        0,
        LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_MAGIC_TALENT),
        },
    );

    // Power of Crystals must have been discarded and Chill (single matching spell) cast directly.
    assert!(
        state.players[0]
            .discard
            .contains(&CardId::from(CARD_POWER_OF_CRYSTALS))
    );
    assert!(
        state.players[0].pending.has_active()
            || !state.active_modifiers.is_empty(),
        "casting Chill must apply its effect or prompt target selection"
    );
}

#[test]
fn magic_talent_manual_discard_select_resolves_secondary_color_spell() {
    // Hand has 2 eligible discards: Power of Crystals (Green primary / Blue secondary)
    // and Stamina (Blue). Only Chill (Blue) is in the offer.
    let mut state = solo_state(&[CARD_MAGIC_TALENT, CARD_POWER_OF_CRYSTALS, CARD_STAMINA]);
    state.offers.spells = vec![CardId::from(CARD_CHILL)];
    enter_pve_attack(&mut state);
    give_token(&mut state, 0, ManaColor::Blue);

    let mut undo = UndoStack::new();
    apply_action(
        &mut state,
        &mut undo,
        0,
        LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_MAGIC_TALENT),
        },
    );

    let Some(ActivePending::Choice(choice)) = state.players[0].pending.active.as_ref() else {
        panic!("expected MagicTalentDiscardSelect");
    };
    let ChoiceResolution::MagicTalentDiscardSelect {
        eligible_hand_indices,
    } = &choice.resolution
    else {
        panic!("expected MagicTalentDiscardSelect, got {:?}", choice.resolution);
    };
    // Index 0 in eligible_hand_indices is Power of Crystals (hand index 1).
    let poc_pos = eligible_hand_indices
        .iter()
        .position(|&idx| state.players[0].hand[idx] == CardId::from(CARD_POWER_OF_CRYSTALS))
        .expect("Power of Crystals must be offered in MagicTalentDiscardSelect");

    // Choice semantics must report Blue (the matching spell color), not primary Green.
    let sem = mk_engine::choice_description::describe_choice_resolution_semantics(
        &choice.resolution,
        poc_pos,
        &state,
        0,
    );
    assert!(matches!(
        sem,
        Some(mk_engine::choice_description::ChoiceResolutionOptionSemantics::CardTarget {
            kind: mk_engine::choice_description::ChoiceCardTargetKind::MagicTalentDiscard {
                color: BasicManaColor::Blue,
            },
            ..
        })
    ));

    resolve_pending_choice(&mut state, 0, poc_pos).unwrap();

    assert!(
        state.players[0]
            .discard
            .contains(&CardId::from(CARD_POWER_OF_CRYSTALS))
    );
    assert!(
        state.players[0].pending.has_active() || !state.active_modifiers.is_empty(),
        "manually selecting Power of Crystals must match secondary Blue and cast Chill"
    );
}

#[test]
fn blood_basic_aa_select_choice_description_agrees_for_dual_color_secondary_match() {
    // Two White-matching AAs in offer: Promise (single White) and Explosive Bolt (Red/White).
    // Verify client choice label agrees with the card gained at each index.
    let mut state = solo_state(&[CARD_BLOOD_OF_ANCIENTS]);
    state.offers.advanced_actions = vec![
        CardId::from(CARD_PROMISE),
        CardId::from(CARD_EXPLOSIVE_BOLT),
    ];
    state.decks.advanced_action_deck = vec![CardId::from(CARD_TRAINING)];
    give_token(&mut state, 0, ManaColor::White);

    let mut undo = UndoStack::new();
    apply_action(
        &mut state,
        &mut undo,
        0,
        LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_BLOOD_OF_ANCIENTS),
        },
    );

    let client = mk_engine::client_state::to_client_state(&state, &state.players[0].id);
    let options = &client.players[0].pending.as_ref().unwrap().options;
    assert_eq!(options, &vec!["Gain Promise", "Gain Explosive Bolt"]);

    resolve_pending_choice(&mut state, 0, 1).unwrap();
    assert!(
        state.players[0]
            .hand
            .contains(&CardId::from(CARD_EXPLOSIVE_BOLT))
    );
}

#[test]
fn training_throwing_white_card_matches_explosive_bolt_in_offer() {
    let mut state = solo_state(&[CARD_TRAINING, CARD_PROMISE]);
    state.offers.advanced_actions = vec![CardId::from(CARD_EXPLOSIVE_BOLT)];
    state.decks.advanced_action_deck = vec![CardId::from(CARD_STAMINA)];

    let mut undo = UndoStack::new();
    apply_action(
        &mut state,
        &mut undo,
        0,
        LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_TRAINING),
        },
    );
    apply_action(
        &mut state,
        &mut undo,
        0,
        LegalAction::ResolveTraining { selection_index: 0 },
    );

    assert!(
        state.players[0]
            .discard
            .contains(&CardId::from(CARD_EXPLOSIVE_BOLT)),
        "Training throwing Promise (White) must gain Explosive Bolt (Red/White)"
    );
}

#[test]
fn book_of_wisdom_powered_dual_color_uses_chosen_spell_color_and_skips_crystal_when_empty() {
    // 2 matching spells (Chill = Blue, Restoration = Green); choosing Chill grants Blue crystal.
    let mut state = solo_state(&[CARD_BOOK_OF_WISDOM, CARD_POWER_OF_CRYSTALS]);
    state.offers.spells = vec![
        CardId::from(CARD_CHILL),
        CardId::from(CARD_RESTORATION),
        CardId::from(CARD_FIREBALL),
    ];
    state.decks.spell_deck = vec![CardId::from(CARD_CHILL)];
    give_token(&mut state, 0, ManaColor::White);

    let mut undo = UndoStack::new();
    apply_action(
        &mut state,
        &mut undo,
        0,
        LegalAction::PlayCardPowered {
            hand_index: 0,
            card_id: CardId::from(CARD_BOOK_OF_WISDOM),
            mana_color: None,
        },
    );
    apply_action(
        &mut state,
        &mut undo,
        0,
        LegalAction::ResolveBookOfWisdom { selection_index: 0 },
    );
    let Some(ActivePending::BookOfWisdom(bow)) = state.players[0].pending.active.as_ref() else {
        panic!("expected BookOfWisdom SelectFromOffer");
    };
    assert_eq!(
        bow.available_offer_cards.as_slice(),
        &[CardId::from(CARD_CHILL), CardId::from(CARD_RESTORATION)]
    );
    assert_eq!(bow.thrown_card_color, None);

    // Choose Chill (Blue).
    apply_action(
        &mut state,
        &mut undo,
        0,
        LegalAction::ResolveBookOfWisdom { selection_index: 0 },
    );
    assert!(state.players[0].hand.contains(&CardId::from(CARD_CHILL)));
    assert_eq!(state.players[0].crystals.blue, 1);
    assert_eq!(state.players[0].crystals.green, 0);

    // 0 matching spells -> no crystal granted for dual-color card.
    let mut empty_state = solo_state(&[CARD_BOOK_OF_WISDOM, CARD_POWER_OF_CRYSTALS]);
    empty_state.offers.spells = vec![CardId::from(CARD_FIREBALL)];
    give_token(&mut empty_state, 0, ManaColor::White);
    let mut undo2 = UndoStack::new();
    apply_action(
        &mut empty_state,
        &mut undo2,
        0,
        LegalAction::PlayCardPowered {
            hand_index: 0,
            card_id: CardId::from(CARD_BOOK_OF_WISDOM),
            mana_color: None,
        },
    );
    apply_action(
        &mut empty_state,
        &mut undo2,
        0,
        LegalAction::ResolveBookOfWisdom { selection_index: 0 },
    );
    let c = &empty_state.players[0].crystals;
    assert_eq!((c.red, c.blue, c.green, c.white), (0, 0, 0, 0));
}

#[test]
fn tome_of_all_spells_with_dual_color_card_offers_spells_of_both_colors() {
    let mut state = solo_state(&[CARD_TOME_OF_ALL_SPELLS, CARD_POWER_OF_CRYSTALS]);
    state.offers.spells = vec![
        CardId::from(CARD_MIST_FORM),   // Blue (Movement, valid outside combat)
        CardId::from(CARD_RESTORATION), // Green
        CardId::from(CARD_FIREBALL),    // Red
    ];

    let mut undo = UndoStack::new();
    apply_action(
        &mut state,
        &mut undo,
        0,
        LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_TOME_OF_ALL_SPELLS),
        },
    );
    apply_action(
        &mut state,
        &mut undo,
        0,
        LegalAction::ResolveTomeOfAllSpells { selection_index: 0 },
    );

    let Some(ActivePending::TomeOfAllSpells(tome)) = state.players[0].pending.active.as_ref()
    else {
        panic!("expected TomeOfAllSpells SelectSpell pending");
    };
    assert_eq!(
        tome.available_spells,
        vec![CardId::from(CARD_MIST_FORM), CardId::from(CARD_RESTORATION)]
    );
}

#[test]
fn druidic_staff_basic_with_dual_color_card_offers_both_color_effects() {
    // Power of Crystals is Green (Heal 3) / Blue (2 Crystals).
    let mut state = solo_state(&[CARD_DRUIDIC_STAFF, CARD_POWER_OF_CRYSTALS, CARD_WOUND]);

    let mut undo = UndoStack::new();
    apply_action(
        &mut state,
        &mut undo,
        0,
        LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_DRUIDIC_STAFF),
        },
    );
    let Some(ActivePending::Choice(choice)) = state.players[0].pending.active.as_ref() else {
        panic!("expected DiscardThenContinue choice");
    };
    assert!(matches!(
        choice.resolution,
        ChoiceResolution::DiscardThenContinue { .. }
    ));
    resolve_pending_choice(&mut state, 0, 0).unwrap();

    let Some(ActivePending::Choice(color_choice)) = state.players[0].pending.active.as_ref() else {
        panic!("expected 2-option color effect choice for Power of Crystals");
    };
    assert_eq!(color_choice.options.len(), 2);
}

#[test]
fn discard_for_crystal_with_dual_color_card_offers_two_crystal_choices() {
    let mut state = solo_state(&[CARD_OFFERING, CARD_POWER_OF_CRYSTALS]);

    let mut queue = EffectQueue::new();
    queue.push(
        CardEffect::DiscardForCrystal { optional: false },
        Some(CardId::from(CARD_OFFERING)),
    );
    let DrainResult::NeedsChoice {
        options,
        resolution,
        ..
    } = queue.drain(&mut state, 0)
    else {
        panic!("expected NeedsChoice for DiscardForCrystal");
    };
    state.players[0].pending.active = Some(ActivePending::Choice(mk_types::pending::PendingChoice {
        card_id: Some(CardId::from(CARD_OFFERING)),
        skill_id: None,
        unit_instance_id: None,
        options,
        continuation: Vec::new(),
        movement_bonus_applied: false,
        resolution,
    }));

    // Choose Power of Crystals (index 1).
    resolve_pending_choice(&mut state, 0, 1).unwrap();

    let Some(ActivePending::Choice(color_choice)) = state.players[0].pending.active.as_ref() else {
        panic!("expected 2-option crystal choice for Power of Crystals");
    };
    let chosen_colors: Vec<_> = color_choice
        .options
        .iter()
        .map(|opt| match opt {
            CardEffect::GainCrystal { color: Some(c) } => *c,
            other => panic!("expected GainCrystal(Some(_)), got {other:?}"),
        })
        .collect();
    assert_eq!(
        chosen_colors,
        vec![BasicManaColor::Green, BasicManaColor::Blue]
    );
}

#[test]
fn dummy_player_sums_both_colors_for_dual_color_third_card() {
    let mut state = create_solo_game(42, Hero::Arythea);
    let dummy = state.dummy_player.as_mut().unwrap();
    dummy.crystals.clear();
    dummy.crystals.insert(BasicManaColor::Green, 1);
    dummy.crystals.insert(BasicManaColor::Blue, 2);
    dummy.deck = vec![
        CardId::from(CARD_MARCH),
        CardId::from(CARD_RAGE),
        CardId::from(CARD_POWER_OF_CRYSTALS),
        CardId::from(CARD_PROMISE),
        CardId::from(CARD_STAMINA),
        CardId::from(CARD_MARCH),
        CardId::from(CARD_RAGE),
    ];

    let turns = precompute_dummy_turns(dummy);
    assert_eq!(turns[0].cards_flipped, 3);
    assert_eq!(turns[0].bonus_flipped, 3);
    assert_eq!(turns[0].matched_color, Some(BasicManaColor::Blue));
}

#[test]
fn volkare_dual_color_reroll_prefers_secondary_color_over_gold_fallback() {
    let mut state = create_solo_game(42, Hero::Arythea);
    state.time_of_day = TimeOfDay::Day;
    state.source.dice = vec![
        SourceDie {
            id: SourceDieId::from(DIE_GOLD),
            color: ManaColor::Gold,
            is_depleted: false,
            taken_by_player_id: None,
        },
        SourceDie {
            id: SourceDieId::from(DIE_BLUE),
            color: ManaColor::Blue,
            is_depleted: false,
            taken_by_player_id: None,
        },
    ];
    let colors = action_card_colors(CARD_POWER_OF_CRYSTALS); // [Green, Blue]
    let rerolled = reroll_volkare_matching_source_die_for_colors(&mut state, &colors);
    assert_eq!(rerolled, Some(SourceDieId::from(DIE_BLUE)));
}

#[test]
fn mind_read_matches_rival_dual_color_card_on_secondary_color() {
    let mut state = create_two_player_game(42, Hero::Arythea, Hero::Tovak);
    state.round_phase = RoundPhase::PlayerTurns;
    state.source.dice.clear();
    state.players[0].hand = vec![CardId::from(CARD_MIND_READ)];
    give_token(&mut state, 0, ManaColor::White);
    // Rival has Explosive Bolt (Red primary / White secondary).
    state.players[1].hand = vec![CardId::from(CARD_EXPLOSIVE_BOLT)];

    let mut undo = UndoStack::new();
    apply_action(
        &mut state,
        &mut undo,
        0,
        LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_MIND_READ),
        },
    );

    let Some(ActivePending::Choice(choice)) = state.players[0].pending.active.as_ref() else {
        panic!("expected MindReadColorSelect");
    };
    let white_idx = match &choice.resolution {
        ChoiceResolution::MindReadColorSelect {
            eligible_colors, ..
        } => eligible_colors
            .iter()
            .position(|c| *c == BasicManaColor::White)
            .unwrap(),
        other => panic!("unexpected resolution: {other:?}"),
    };
    resolve_pending_choice(&mut state, 0, white_idx).unwrap();

    assert!(
        state.players[1]
            .discard
            .contains(&CardId::from(CARD_EXPLOSIVE_BOLT)),
        "Mind Read choosing White must force rival to discard Explosive Bolt (Red/White)"
    );
}
