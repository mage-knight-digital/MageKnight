//! Regression tests for Spell and Advanced Action offer replenishment (#1645).

use arrayvec::ArrayVec;
use mk_data::cards::{
    CARD_AGILITY, CARD_BLOOD_RAGE, CARD_BOOK_OF_WISDOM, CARD_CHILL, CARD_DIPLOMACY, CARD_FIREBALL,
    CARD_IN_NEED, CARD_INTIMIDATE, CARD_MAGIC_TALENT, CARD_MANA_BOLT, CARD_MARCH, CARD_PROMISE,
    CARD_RAGE, CARD_RESTORATION, CARD_SNOWSTORM, CARD_TREMOR, CARD_WOUND,
};
use mk_data::offers::{refresh_offer_slots, AA_OFFER_SIZE, SPELL_OFFER_SIZE};
use mk_data::skills::{
    SKILL_ARYTHEA_BURNING_POWER, SKILL_ARYTHEA_DARK_PATHS, SKILL_TOVAK_MOTIVATION,
};
use mk_engine::{
    action_pipeline::apply_legal_action,
    dummy_player::process_dummy_offer_gains,
    legal_actions::enumerate_legal_actions_with_undo,
    setup::create_solo_game,
    undo::UndoStack,
};
use mk_types::{
    enums::{BasicManaColor, Hero, ManaColor, RoundPhase, SiteType, Terrain, TileId},
    hex::HexCoord,
    ids::{CardId, SkillId},
    legal_action::LegalAction,
    pending::{ActivePending, LevelUpRewardPhase, PendingLevelUpReward, SiteReward},
    state::{GameState, HexState, ManaToken, ManaTokenSource, PlayerFlags, Site},
};

fn mana_token(color: ManaColor) -> ManaToken {
    ManaToken {
        color,
        source: ManaTokenSource::Effect,
        cannot_power_spells: false,
    }
}

fn apply_enumerated(state: &mut GameState, undo: &mut UndoStack, action: LegalAction) {
    let legal = enumerate_legal_actions_with_undo(state, 0, undo);
    assert!(
        legal.actions.contains(&action),
        "{action:?} not in {:?}",
        legal.actions
    );
    apply_legal_action(state, undo, 0, &action, legal.epoch).unwrap();
}

fn place_player_on_site(
    state: &mut GameState,
    site_type: SiteType,
    is_conquered: bool,
    city_color: Option<BasicManaColor>,
) {
    let coord = HexCoord { q: 88, r: 88 };
    let owner = if is_conquered {
        Some(state.players[0].id.clone())
    } else {
        None
    };
    let hex = HexState {
        coord,
        terrain: Terrain::Plains,
        tile_id: TileId::StartingA,
        site: Some(Site {
            site_type,
            owner,
            is_conquered,
            is_burned: false,
            is_secret: false,
            city_color,
            mine_color: None,
            deep_mine_colors: None,
        }),
        rampaging_enemies: ArrayVec::new(),
        enemies: ArrayVec::new(),
        ruins_token: None,
        shield_tokens: Vec::new(),
    };
    state.map.hexes.insert(coord.key(), hex);
    state.players[0].position = Some(coord);
}

#[test]
fn select_reward_aa_replenishes_top_slot_before_dummy_offer_gain() {
    let mut state = create_solo_game(42, Hero::Arythea);
    state.round_phase = RoundPhase::PlayerTurns;
    state.offers.advanced_actions = vec![
        CardId::from(CARD_AGILITY),
        CardId::from(CARD_DIPLOMACY),
        CardId::from(CARD_IN_NEED),
    ];
    state.decks.advanced_action_deck = vec![CardId::from(CARD_BLOOD_RAGE)];
    state.players[0].pending.active = Some(ActivePending::SiteRewardChoice {
        reward: SiteReward::AdvancedAction { count: 1 },
        reward_index: 0,
    });

    let mut undo = UndoStack::new();
    apply_enumerated(
        &mut state,
        &mut undo,
        LegalAction::SelectReward {
            card_id: CardId::from(CARD_DIPLOMACY),
            reward_index: 1,
            unit_id: None,
        },
    );

    assert_eq!(
        state.offers.advanced_actions,
        vec![
            CardId::from(CARD_BLOOD_RAGE),
            CardId::from(CARD_AGILITY),
            CardId::from(CARD_IN_NEED),
        ]
    );
    assert!(state.decks.advanced_action_deck.is_empty());

    let dummy = state.dummy_player.as_mut().expect("solo game has dummy player");
    let discard_len_before = dummy.discard.len();
    process_dummy_offer_gains(dummy, &mut state.offers.advanced_actions, &state.offers.spells);

    assert_eq!(dummy.discard.len(), discard_len_before + 1);
    assert_eq!(dummy.discard.last(), Some(&CardId::from(CARD_IN_NEED)));
    assert_eq!(
        state.offers.advanced_actions,
        vec![CardId::from(CARD_BLOOD_RAGE), CardId::from(CARD_AGILITY)]
    );
}

#[test]
fn select_reward_spell_two_consecutive_picks_replenish_top() {
    let mut state = create_solo_game(42, Hero::Arythea);
    state.round_phase = RoundPhase::PlayerTurns;
    state.offers.spells = vec![
        CardId::from(CARD_SNOWSTORM),
        CardId::from(CARD_FIREBALL),
        CardId::from(CARD_TREMOR),
    ];
    state.decks.spell_deck = vec![
        CardId::from(CARD_MANA_BOLT),
        CardId::from(CARD_CHILL),
        CardId::from(CARD_RESTORATION),
    ];
    state.players[0].pending.active = Some(ActivePending::SiteRewardChoice {
        reward: SiteReward::Spell { count: 2 },
        reward_index: 0,
    });

    let mut undo = UndoStack::new();
    apply_enumerated(
        &mut state,
        &mut undo,
        LegalAction::SelectReward {
            card_id: CardId::from(CARD_FIREBALL),
            reward_index: 1,
            unit_id: None,
        },
    );

    assert_eq!(
        state.offers.spells,
        vec![
            CardId::from(CARD_MANA_BOLT),
            CardId::from(CARD_SNOWSTORM),
            CardId::from(CARD_TREMOR),
        ]
    );
    assert_eq!(
        state.decks.spell_deck,
        vec![CardId::from(CARD_CHILL), CardId::from(CARD_RESTORATION)]
    );
    assert!(matches!(
        state.players[0].pending.active,
        Some(ActivePending::SiteRewardChoice {
            reward: SiteReward::Spell { count: 1 },
            ..
        })
    ));

    apply_enumerated(
        &mut state,
        &mut undo,
        LegalAction::SelectReward {
            card_id: CardId::from(CARD_TREMOR),
            reward_index: 2,
            unit_id: None,
        },
    );

    assert_eq!(
        state.offers.spells,
        vec![
            CardId::from(CARD_CHILL),
            CardId::from(CARD_MANA_BOLT),
            CardId::from(CARD_SNOWSTORM),
        ]
    );
    assert_eq!(state.decks.spell_deck, vec![CardId::from(CARD_RESTORATION)]);
    assert!(state.players[0].pending.active.is_none());
}

#[test]
fn buy_spell_at_mage_tower_and_round_refresh_preserve_offer_order() {
    let mut state = create_solo_game(42, Hero::Arythea);
    state.round_phase = RoundPhase::PlayerTurns;
    place_player_on_site(&mut state, SiteType::MageTower, true, None);
    state.players[0].flags.insert(PlayerFlags::IS_INTERACTING);
    state.players[0].influence_points = 10;
    state.players[0].pure_mana.push(mana_token(ManaColor::Red));
    state.offers.spells = vec![
        CardId::from(CARD_SNOWSTORM),
        CardId::from(CARD_FIREBALL),
        CardId::from(CARD_TREMOR),
    ];
    state.decks.spell_deck = vec![CardId::from(CARD_MANA_BOLT), CardId::from(CARD_CHILL)];

    let mut undo = UndoStack::new();
    apply_enumerated(
        &mut state,
        &mut undo,
        LegalAction::BuySpell {
            card_id: CardId::from(CARD_FIREBALL),
            offer_index: 1,
            mana_color: BasicManaColor::Red,
        },
    );

    assert_eq!(
        state.offers.spells,
        vec![
            CardId::from(CARD_MANA_BOLT),
            CardId::from(CARD_SNOWSTORM),
            CardId::from(CARD_TREMOR),
        ]
    );
    assert_eq!(state.decks.spell_deck, vec![CardId::from(CARD_CHILL)]);

    refresh_offer_slots(
        &mut state.offers.spells,
        &mut state.decks.spell_deck,
        SPELL_OFFER_SIZE,
        true,
        false,
    );

    assert_eq!(
        state.offers.spells,
        vec![
            CardId::from(CARD_CHILL),
            CardId::from(CARD_MANA_BOLT),
            CardId::from(CARD_SNOWSTORM),
        ]
    );
    assert_eq!(state.decks.spell_deck, vec![CardId::from(CARD_TREMOR)]);
}

#[test]
fn buy_spell_at_blue_city_replenishes_top_slot() {
    let mut state = create_solo_game(42, Hero::Arythea);
    state.round_phase = RoundPhase::PlayerTurns;
    place_player_on_site(&mut state, SiteType::City, true, Some(BasicManaColor::Blue));
    state.players[0].flags.insert(PlayerFlags::IS_INTERACTING);
    state.players[0].influence_points = 10;
    state.players[0].pure_mana.push(mana_token(ManaColor::Red));
    state.offers.spells = vec![
        CardId::from(CARD_SNOWSTORM),
        CardId::from(CARD_FIREBALL),
        CardId::from(CARD_TREMOR),
    ];
    state.decks.spell_deck = vec![CardId::from(CARD_MANA_BOLT), CardId::from(CARD_CHILL)];

    let mut undo = UndoStack::new();
    apply_enumerated(
        &mut state,
        &mut undo,
        LegalAction::BuySpell {
            card_id: CardId::from(CARD_FIREBALL),
            offer_index: 1,
            mana_color: BasicManaColor::Red,
        },
    );

    assert_eq!(state.players[0].deck[0], CardId::from(CARD_FIREBALL));
    assert_eq!(
        state.offers.spells,
        vec![
            CardId::from(CARD_MANA_BOLT),
            CardId::from(CARD_SNOWSTORM),
            CardId::from(CARD_TREMOR),
        ]
    );
    assert_eq!(state.decks.spell_deck, vec![CardId::from(CARD_CHILL)]);
}

#[test]
fn buy_city_aa_at_green_city_and_round_refresh_preserve_offer_order() {
    let mut state = create_solo_game(42, Hero::Arythea);
    state.round_phase = RoundPhase::PlayerTurns;
    place_player_on_site(&mut state, SiteType::City, true, Some(BasicManaColor::Green));
    state.players[0].flags.insert(PlayerFlags::IS_INTERACTING);
    state.players[0].influence_points = 10;
    state.offers.advanced_actions = vec![
        CardId::from(CARD_AGILITY),
        CardId::from(CARD_DIPLOMACY),
        CardId::from(CARD_IN_NEED),
    ];
    state.decks.advanced_action_deck =
        vec![CardId::from(CARD_BLOOD_RAGE), CardId::from(CARD_INTIMIDATE)];

    let mut undo = UndoStack::new();
    apply_enumerated(
        &mut state,
        &mut undo,
        LegalAction::BuyCityAdvancedAction {
            card_id: CardId::from(CARD_DIPLOMACY),
            offer_index: 1,
        },
    );

    assert_eq!(state.players[0].deck[0], CardId::from(CARD_DIPLOMACY));
    assert_eq!(
        state.offers.advanced_actions,
        vec![
            CardId::from(CARD_BLOOD_RAGE),
            CardId::from(CARD_AGILITY),
            CardId::from(CARD_IN_NEED),
        ]
    );
    assert_eq!(
        state.decks.advanced_action_deck,
        vec![CardId::from(CARD_INTIMIDATE)]
    );

    refresh_offer_slots(
        &mut state.offers.advanced_actions,
        &mut state.decks.advanced_action_deck,
        AA_OFFER_SIZE,
        true,
        false,
    );

    assert_eq!(
        state.offers.advanced_actions,
        vec![
            CardId::from(CARD_INTIMIDATE),
            CardId::from(CARD_BLOOD_RAGE),
            CardId::from(CARD_AGILITY),
        ]
    );
    assert_eq!(
        state.decks.advanced_action_deck,
        vec![CardId::from(CARD_IN_NEED)]
    );
}

#[test]
fn magic_talent_powered_draws_deck_top_inserts_offer_top_and_sets_checkpoint() {
    for (initial_deck, expected_offer, expected_deck, expect_undo_allowed) in [
        (
            vec![CardId::from(CARD_MANA_BOLT), CardId::from(CARD_RESTORATION)],
            vec![
                CardId::from(CARD_MANA_BOLT),
                CardId::from(CARD_SNOWSTORM),
                CardId::from(CARD_TREMOR),
            ],
            vec![CardId::from(CARD_RESTORATION)],
            false,
        ),
        (
            vec![],
            vec![CardId::from(CARD_SNOWSTORM), CardId::from(CARD_TREMOR)],
            vec![],
            true,
        ),
    ] {
        let mut state = create_solo_game(42, Hero::Arythea);
        state.round_phase = RoundPhase::PlayerTurns;
        state.source.dice.clear();
        state.players[0].hand = vec![CardId::from(CARD_MAGIC_TALENT), CardId::from(CARD_PROMISE)];
        state.players[0].pure_mana.push(mana_token(ManaColor::Blue));
        state.players[0].pure_mana.push(mana_token(ManaColor::Red));
        state.offers.spells = vec![
            CardId::from(CARD_SNOWSTORM),
            CardId::from(CARD_FIREBALL),
            CardId::from(CARD_TREMOR),
        ];
        state.decks.spell_deck = initial_deck;

        let mut undo = UndoStack::new();
        apply_enumerated(
            &mut state,
            &mut undo,
            LegalAction::PlayCardPowered {
                hand_index: 0,
                card_id: CardId::from(CARD_MAGIC_TALENT),
                mana_color: Some(BasicManaColor::Blue),
            },
        );

        assert!(!state.players[0].pending.has_active());
        assert!(state.players[0].discard.contains(&CardId::from(CARD_FIREBALL)));
        assert_eq!(state.offers.spells, expected_offer);
        assert_eq!(state.decks.spell_deck, expected_deck);
        assert_eq!(undo.can_undo(), expect_undo_allowed);

        let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
        assert_eq!(
            legal.actions.contains(&LegalAction::Undo),
            expect_undo_allowed
        );
    }
}

#[test]
fn book_of_wisdom_powered_draws_deck_top_inserts_offer_top_and_sets_checkpoint() {
    for (initial_deck, expected_offer, expected_deck, expect_undo_allowed) in [
        (
            vec![CardId::from(CARD_MANA_BOLT), CardId::from(CARD_RESTORATION)],
            vec![
                CardId::from(CARD_MANA_BOLT),
                CardId::from(CARD_SNOWSTORM),
                CardId::from(CARD_TREMOR),
            ],
            vec![CardId::from(CARD_RESTORATION)],
            false,
        ),
        (
            vec![],
            vec![CardId::from(CARD_SNOWSTORM), CardId::from(CARD_TREMOR)],
            vec![],
            true,
        ),
    ] {
        let mut state = create_solo_game(42, Hero::Arythea);
        state.round_phase = RoundPhase::PlayerTurns;
        state.source.dice.clear();
        state.players[0].hand = vec![
            CardId::from(CARD_BOOK_OF_WISDOM),
            CardId::from(CARD_WOUND),
            CardId::from(CARD_MARCH),
            CardId::from(CARD_RAGE),
        ];
        state.offers.spells = vec![
            CardId::from(CARD_SNOWSTORM),
            CardId::from(CARD_FIREBALL),
            CardId::from(CARD_TREMOR),
        ];
        state.decks.spell_deck = initial_deck;
        let player_deck_top_before = state.players[0].deck.first().cloned();

        let mut undo = UndoStack::new();
        apply_enumerated(
            &mut state,
            &mut undo,
            LegalAction::PlayCardPowered {
                hand_index: 0,
                card_id: CardId::from(CARD_BOOK_OF_WISDOM),
                mana_color: None,
            },
        );
        apply_enumerated(
            &mut state,
            &mut undo,
            LegalAction::ResolveBookOfWisdom { selection_index: 2 },
        );

        assert!(!state.players[0].pending.has_active());
        assert!(state.players[0].hand.contains(&CardId::from(CARD_FIREBALL)));
        assert_eq!(state.players[0].deck.first().cloned(), player_deck_top_before);
        assert_eq!(state.players[0].crystals.red, 1);
        assert_eq!(state.offers.spells, expected_offer);
        assert_eq!(state.decks.spell_deck, expected_deck);
        assert_eq!(undo.can_undo(), expect_undo_allowed);

        let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
        assert_eq!(
            legal.actions.contains(&LegalAction::Undo),
            expect_undo_allowed
        );
    }
}

#[test]
fn learn_monastery_aa_does_not_touch_main_aa_deck_or_offer() {
    let mut state = create_solo_game(42, Hero::Arythea);
    state.round_phase = RoundPhase::PlayerTurns;
    place_player_on_site(&mut state, SiteType::Monastery, false, None);
    state.players[0].flags.insert(PlayerFlags::IS_INTERACTING);
    state.players[0].influence_points = 10;
    state.offers.monastery_advanced_actions =
        vec![CardId::from(CARD_BLOOD_RAGE), CardId::from(CARD_INTIMIDATE)];
    let main_offer_before = vec![
        CardId::from(CARD_AGILITY),
        CardId::from(CARD_DIPLOMACY),
        CardId::from(CARD_IN_NEED),
    ];
    let main_deck_before = vec![CardId::from(CARD_INTIMIDATE)];
    state.offers.advanced_actions = main_offer_before.clone();
    state.decks.advanced_action_deck = main_deck_before.clone();

    let mut undo = UndoStack::new();
    apply_enumerated(
        &mut state,
        &mut undo,
        LegalAction::LearnAdvancedAction {
            card_id: CardId::from(CARD_BLOOD_RAGE),
            offer_index: 0,
        },
    );

    assert_eq!(state.players[0].deck[0], CardId::from(CARD_BLOOD_RAGE));
    assert_eq!(
        state.offers.monastery_advanced_actions,
        vec![CardId::from(CARD_INTIMIDATE)]
    );
    assert_eq!(state.offers.advanced_actions, main_offer_before);
    assert_eq!(state.decks.advanced_action_deck, main_deck_before);
}

#[test]
fn level_up_aa_common_pool_and_drawn_skill_replenish_top_slot() {
    // 1. Common pool skill -> forced lowest AA popped, replenished from deck top to offer[0].
    let mut state = create_solo_game(42, Hero::Arythea);
    state.round_phase = RoundPhase::PlayerTurns;
    state.offers.common_skills = vec![SkillId::from(SKILL_TOVAK_MOTIVATION)];
    state.offers.advanced_actions = vec![
        CardId::from(CARD_AGILITY),
        CardId::from(CARD_DIPLOMACY),
        CardId::from(CARD_IN_NEED),
    ];
    state.decks.advanced_action_deck =
        vec![CardId::from(CARD_BLOOD_RAGE), CardId::from(CARD_INTIMIDATE)];
    let mut drawn_skills = ArrayVec::new();
    drawn_skills.push(SkillId::from(SKILL_ARYTHEA_DARK_PATHS));
    drawn_skills.push(SkillId::from(SKILL_ARYTHEA_BURNING_POWER));
    state.players[0].pending.active = Some(ActivePending::LevelUpReward(PendingLevelUpReward {
        level: 2,
        drawn_skills: drawn_skills.clone(),
        phase: LevelUpRewardPhase::SelectSkill,
    }));

    let mut undo = UndoStack::new();
    apply_enumerated(
        &mut state,
        &mut undo,
        LegalAction::ChooseLevelUpSkill {
            skill_index: 0,
            from_common_pool: true,
        },
    );

    assert_eq!(state.players[0].deck[0], CardId::from(CARD_IN_NEED));
    assert_eq!(
        state.offers.advanced_actions,
        vec![
            CardId::from(CARD_BLOOD_RAGE),
            CardId::from(CARD_AGILITY),
            CardId::from(CARD_DIPLOMACY),
        ]
    );
    assert_eq!(
        state.decks.advanced_action_deck,
        vec![CardId::from(CARD_INTIMIDATE)]
    );

    // 2. Drawn skill -> chosen middle AA removed, replenished from deck top to offer[0].
    let mut state = create_solo_game(42, Hero::Arythea);
    state.round_phase = RoundPhase::PlayerTurns;
    state.offers.advanced_actions = vec![
        CardId::from(CARD_AGILITY),
        CardId::from(CARD_DIPLOMACY),
        CardId::from(CARD_IN_NEED),
    ];
    state.decks.advanced_action_deck =
        vec![CardId::from(CARD_BLOOD_RAGE), CardId::from(CARD_INTIMIDATE)];
    state.players[0].pending.active = Some(ActivePending::LevelUpReward(PendingLevelUpReward {
        level: 2,
        drawn_skills,
        phase: LevelUpRewardPhase::SelectSkill,
    }));

    let mut undo = UndoStack::new();
    apply_enumerated(
        &mut state,
        &mut undo,
        LegalAction::ChooseLevelUpSkill {
            skill_index: 0,
            from_common_pool: false,
        },
    );
    apply_enumerated(
        &mut state,
        &mut undo,
        LegalAction::ChooseLevelUpAdvancedAction {
            advanced_action_id: CardId::from(CARD_DIPLOMACY),
        },
    );

    assert_eq!(state.players[0].deck[0], CardId::from(CARD_DIPLOMACY));
    assert_eq!(
        state.offers.advanced_actions,
        vec![
            CardId::from(CARD_BLOOD_RAGE),
            CardId::from(CARD_AGILITY),
            CardId::from(CARD_IN_NEED),
        ]
    );
    assert_eq!(
        state.decks.advanced_action_deck,
        vec![CardId::from(CARD_INTIMIDATE)]
    );
}
