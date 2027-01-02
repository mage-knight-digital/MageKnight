//! Tests for shared commerce eligibility, cost calculations, action ordering,
//! and pre-mutation transaction validation (#1255).

use super::*;
use arrayvec::ArrayVec;
use mk_data::cards::{
    CARD_AGILITY, CARD_BLOOD_RAGE, CARD_CALL_TO_ARMS, CARD_CHARM, CARD_CONCENTRATION,
    CARD_CRYSTAL_MASTERY, CARD_FIREBALL, CARD_HEROIC_TALE, CARD_ICE_BOLT,
    CARD_KRANG_RUTHLESS_COERCION, CARD_MARCH, CARD_MAXIMAL_EFFECT, CARD_NOROWAS_NOBLE_MANNERS,
    CARD_POWER_OF_CRYSTALS, CARD_PROMISE, CARD_RESTORATION, CARD_RUBY_RING, CARD_SNOWSTORM,
    CARD_WOUND,
};
use mk_data::enemies::ENEMY_PROWLERS;
use mk_data::sites::MAX_REPUTATION;
use mk_data::skills::SKILL_NOROWAS_BONDS_OF_LOYALTY;
use mk_data::units::{
    UNIT_ALTEM_MAGES, UNIT_FORESTERS, UNIT_GUARDIAN_GOLEMS, UNIT_HERBALIST, UNIT_HERO_BLUE,
    UNIT_NORTHERN_MONKS, UNIT_PEASANTS, UNIT_SCOUTS, UNIT_THUGS, UNIT_UTEM_GUARDSMEN,
    UNIT_UTEM_SWORDSMEN,
};
use mk_types::hex::HexCoord;
use mk_types::ids::{PlayerId, UnitId, UnitInstanceId};
use mk_types::modifier::{
    ModifierDuration, ModifierEffect, ModifierScope, ModifierSource, RuleOverride,
};
use mk_types::state::{ManaToken, ManaTokenSource};



const INSTANCE_WOUNDED: &str = "u_wounded";
const INSTANCE_EXISTING: &str = "u_existing";
const PLAYER_OTHER: &str = "player_other";

fn place_site(
    state: &mut GameState,
    site_type: SiteType,
    is_conquered: bool,
    owner: Option<PlayerId>,
    city_color: Option<BasicManaColor>,
    shield_tokens: Vec<PlayerId>,
) -> HexCoord {
    let coord = HexCoord { q: 77, r: 77 };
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
        shield_tokens,
    };
    state.map.hexes.insert(coord.key(), hex);
    state.players[0].position = Some(coord);
    coord
}

fn commerce_actions(actions: &[LegalAction]) -> Vec<LegalAction> {
    actions
        .iter()
        .filter(|a| {
            matches!(
                a,
                LegalAction::InteractSite { .. }
                    | LegalAction::HealUnitAtSite { .. }
                    | LegalAction::BuySpell { .. }
                    | LegalAction::LearnAdvancedAction { .. }
                    | LegalAction::BuyCityAdvancedAction { .. }
                    | LegalAction::BuyCityAdvancedActionFromDeck
                    | LegalAction::BuyArtifact
                    | LegalAction::AddEliteToOffer
                    | LegalAction::RecruitUnit { .. }
            )
        })
        .cloned()
        .collect()
}

fn assert_rejected_preserves_state_and_undo(
    state: &mut GameState,
    undo: &mut UndoStack,
    action: &LegalAction,
    context: &str,
) {
    let state_before = serde_json::to_value(&*state).expect("serialize pre-rejection state");
    let undo_depth_before = undo.depth();
    let checkpoint_before = undo.is_checkpoint_active();
    let epoch = state.action_epoch;

    let result = apply_legal_action(state, undo, 0, action, epoch);
    assert!(result.is_err(), "{context}: expected Err, got {result:?}");

    let state_after = serde_json::to_value(&*state).expect("serialize post-rejection state");
    assert_eq!(
        state_after, state_before,
        "{context}: GameState mutated on rejected purchase"
    );
    assert_eq!(
        undo.depth(),
        undo_depth_before,
        "{context}: undo depth mutated on rejection"
    );
    assert_eq!(
        undo.is_checkpoint_active(),
        checkpoint_before,
        "{context}: undo checkpoint mutated on rejection"
    );
}

// =========================================================================
// Characterization: legal action order and costs across village, monastery, cities
// =========================================================================

#[test]
fn village_commerce_preserves_order_and_costs() {
    let mut state = setup_playing_game(vec![CARD_WOUND, CARD_WOUND, CARD_MARCH]);
    place_site(&mut state, SiteType::Village, false, None, None, vec![]);
    state.players[0].flags.insert(PlayerFlags::IS_INTERACTING);
    state.players[0].level = 3; // 2 command slots
    state.players[0].reputation = 2; // +1 blanket bonus
    state.players[0].influence_points = 6; // effective = 7
    state.players[0]
        .units
        .push(make_unit(INSTANCE_WOUNDED, UNIT_PEASANTS, 1, true));
    state.offers.units = vec![
        UnitId::from(UNIT_PEASANTS),       // Village, base 4 -> cost 4
        UnitId::from(UNIT_UTEM_SWORDSMEN), // Keep only -> skipped at Village
        UnitId::from(UNIT_THUGS),          // Village, base 5, reversed rep (+2) -> cost 7
        UnitId::from(UNIT_HERBALIST),      // Village, base 3 -> cost 3
    ];

    let legal = enumerate_legal_actions_with_undo(&state, 0, &UndoStack::new());
    let actual = commerce_actions(&legal.actions);
    let expected = vec![
        LegalAction::InteractSite { healing: 1 },
        LegalAction::InteractSite { healing: 2 },
        LegalAction::HealUnitAtSite {
            unit_instance_id: UnitInstanceId::from(INSTANCE_WOUNDED),
        },
        LegalAction::RecruitUnit {
            unit_id: UnitId::from(UNIT_PEASANTS),
            offer_index: 0,
            influence_cost: 4,
            use_bonds_of_loyalty: false,
            discount_reputation_penalty: 0,
            mana_color: None,
        },
        LegalAction::RecruitUnit {
            unit_id: UnitId::from(UNIT_THUGS),
            offer_index: 2,
            influence_cost: 7,
            use_bonds_of_loyalty: false,
            discount_reputation_penalty: 0,
            mana_color: None,
        },
        LegalAction::RecruitUnit {
            unit_id: UnitId::from(UNIT_HERBALIST),
            offer_index: 3,
            influence_cost: 3,
            use_bonds_of_loyalty: false,
            discount_reputation_penalty: 0,
            mana_color: None,
        },
    ];
    assert_eq!(actual, expected);
}

#[test]
fn monastery_commerce_preserves_order_and_costs() {
    let mut state = setup_playing_game(vec![CARD_WOUND, CARD_WOUND, CARD_MARCH]);
    place_site(&mut state, SiteType::Monastery, false, None, None, vec![]);
    state.players[0].flags.insert(PlayerFlags::IS_INTERACTING);
    state.players[0].level = 3; // 2 command slots
    state.players[0].influence_points = 6; // monastery heal = 2/HP (can heal 2), AA = 6
    state.players[0]
        .units
        .push(make_unit(INSTANCE_WOUNDED, UNIT_UTEM_GUARDSMEN, 2, true));
    state.offers.monastery_advanced_actions = vec![
        CardId::from(CARD_CRYSTAL_MASTERY),
        CardId::from(CARD_POWER_OF_CRYSTALS),
    ];
    state.offers.units = vec![
        UnitId::from(UNIT_PEASANTS),       // Village only -> skipped
        UnitId::from(UNIT_HERBALIST),      // Village/Monastery, cost 3
        UnitId::from(UNIT_NORTHERN_MONKS), // Monastery, cost 7 -> unaffordable with 6
    ];

    let legal = enumerate_legal_actions_with_undo(&state, 0, &UndoStack::new());
    let actual = commerce_actions(&legal.actions);
    let expected = vec![
        LegalAction::InteractSite { healing: 1 },
        LegalAction::InteractSite { healing: 2 },
        LegalAction::HealUnitAtSite {
            unit_instance_id: UnitInstanceId::from(INSTANCE_WOUNDED),
        },
        LegalAction::LearnAdvancedAction {
            card_id: CardId::from(CARD_CRYSTAL_MASTERY),
            offer_index: 0,
        },
        LegalAction::LearnAdvancedAction {
            card_id: CardId::from(CARD_POWER_OF_CRYSTALS),
            offer_index: 1,
        },
        LegalAction::RecruitUnit {
            unit_id: UnitId::from(UNIT_HERBALIST),
            offer_index: 1,
            influence_cost: 3,
            use_bonds_of_loyalty: false,
            discount_reputation_penalty: 0,
            mana_color: None,
        },
    ];
    assert_eq!(actual, expected);
}

#[test]
fn city_commerce_preserves_order_and_costs_for_all_colors() {
    // Blue City: BuySpell (affordable only, in offer order) then RecruitUnit (city-eligible)
    {
        let mut state = setup_playing_game(vec![CARD_MARCH]);
        let pid = state.players[0].id.clone();
        place_site(
            &mut state,
            SiteType::City,
            true,
            Some(pid.clone()),
            Some(BasicManaColor::Blue),
            vec![pid], // +1 shield
        );
        state.players[0].flags.insert(PlayerFlags::IS_INTERACTING);
        state.players[0].influence_points = 6; // 6 + 1 shield = 7
        state.players[0].pure_mana.push(ManaToken {
            color: ManaColor::Red,
            source: ManaTokenSource::Effect,
            cannot_power_spells: false,
        });
        state.players[0].crystals.blue = 1;
        state.offers.spells = vec![
            CardId::from(CARD_FIREBALL),    // Red -> affordable
            CardId::from(CARD_RESTORATION), // Green -> not affordable
            CardId::from(CARD_SNOWSTORM),   // Blue -> affordable via crystal
        ];
        state.offers.units = vec![
            UnitId::from(UNIT_PEASANTS), // Village only -> skipped in Blue City
            UnitId::from(UNIT_SCOUTS),   // City, cost 4
        ];

        let legal = enumerate_legal_actions_with_undo(&state, 0, &UndoStack::new());
        assert_eq!(
            commerce_actions(&legal.actions),
            vec![
                LegalAction::BuySpell {
                    card_id: CardId::from(CARD_FIREBALL),
                    offer_index: 0,
                    mana_color: BasicManaColor::Red,
                },
                LegalAction::BuySpell {
                    card_id: CardId::from(CARD_SNOWSTORM),
                    offer_index: 2,
                    mana_color: BasicManaColor::Blue,
                },
                LegalAction::RecruitUnit {
                    unit_id: UnitId::from(UNIT_SCOUTS),
                    offer_index: 1,
                    influence_cost: 4,
                    use_bonds_of_loyalty: false,
                    discount_reputation_penalty: 0,
                    mana_color: None,
                },
            ]
        );
    }

    // Green City: BuyCityAdvancedAction in offer order, then BuyCityAdvancedActionFromDeck, then RecruitUnit
    {
        let mut state = setup_playing_game(vec![CARD_MARCH]);
        let pid = state.players[0].id.clone();
        place_site(
            &mut state,
            SiteType::City,
            true,
            Some(pid),
            Some(BasicManaColor::Green),
            vec![],
        );
        state.players[0].flags.insert(PlayerFlags::IS_INTERACTING);
        state.players[0].influence_points = 6;
        state.offers.advanced_actions =
            vec![CardId::from(CARD_BLOOD_RAGE), CardId::from(CARD_ICE_BOLT)];
        state.decks.advanced_action_deck = vec![CardId::from(CARD_AGILITY)];
        state.offers.units = vec![UnitId::from(UNIT_SCOUTS)];

        let legal = enumerate_legal_actions_with_undo(&state, 0, &UndoStack::new());
        assert_eq!(
            commerce_actions(&legal.actions),
            vec![
                LegalAction::BuyCityAdvancedAction {
                    card_id: CardId::from(CARD_BLOOD_RAGE),
                    offer_index: 0,
                },
                LegalAction::BuyCityAdvancedAction {
                    card_id: CardId::from(CARD_ICE_BOLT),
                    offer_index: 1,
                },
                LegalAction::BuyCityAdvancedActionFromDeck,
                LegalAction::RecruitUnit {
                    unit_id: UnitId::from(UNIT_SCOUTS),
                    offer_index: 0,
                    influence_cost: 4,
                    use_bonds_of_loyalty: false,
                    discount_reputation_penalty: 0,
                    mana_color: None,
                },
            ]
        );
    }

    // Red City: BuyArtifact then RecruitUnit
    {
        let mut state = setup_playing_game(vec![CARD_MARCH]);
        let pid = state.players[0].id.clone();
        place_site(
            &mut state,
            SiteType::City,
            true,
            Some(pid),
            Some(BasicManaColor::Red),
            vec![],
        );
        state.players[0].flags.insert(PlayerFlags::IS_INTERACTING);
        state.players[0].influence_points = 12;
        state.decks.artifact_deck = vec![CardId::from(CARD_RUBY_RING)];
        state.offers.units = vec![UnitId::from(UNIT_SCOUTS)];

        let legal = enumerate_legal_actions_with_undo(&state, 0, &UndoStack::new());
        assert_eq!(
            commerce_actions(&legal.actions),
            vec![
                LegalAction::BuyArtifact,
                LegalAction::RecruitUnit {
                    unit_id: UnitId::from(UNIT_SCOUTS),
                    offer_index: 0,
                    influence_cost: 4,
                    use_bonds_of_loyalty: false,
                    discount_reputation_penalty: 0,
                    mana_color: None,
                },
            ]
        );
    }

    // White City: AddEliteToOffer then RecruitUnit (all unit types, including village-only)
    {
        let mut state = setup_playing_game(vec![CARD_MARCH]);
        let pid = state.players[0].id.clone();
        place_site(
            &mut state,
            SiteType::City,
            true,
            Some(pid),
            Some(BasicManaColor::White),
            vec![],
        );
        state.players[0].flags.insert(PlayerFlags::IS_INTERACTING);
        state.players[0].influence_points = 5;
        state.decks.elite_unit_deck = vec![UnitId::from(UNIT_ALTEM_MAGES)];
        state.offers.units = vec![UnitId::from(UNIT_PEASANTS), UnitId::from(UNIT_SCOUTS)];

        let legal = enumerate_legal_actions_with_undo(&state, 0, &UndoStack::new());
        assert_eq!(
            commerce_actions(&legal.actions),
            vec![
                LegalAction::AddEliteToOffer,
                LegalAction::RecruitUnit {
                    unit_id: UnitId::from(UNIT_PEASANTS),
                    offer_index: 0,
                    influence_cost: 4,
                    use_bonds_of_loyalty: false,
                    discount_reputation_penalty: 0,
                    mana_color: None,
                },
                LegalAction::RecruitUnit {
                    unit_id: UnitId::from(UNIT_SCOUTS),
                    offer_index: 1,
                    influence_cost: 4,
                    use_bonds_of_loyalty: false,
                    discount_reputation_penalty: 0,
                    mana_color: None,
                },
            ]
        );
    }
}

// =========================================================================
// Reputation & city shield bonuses (player isolation + single application)
// =========================================================================

#[test]
fn city_shield_bonus_counts_only_current_players_shields_and_combines_with_reputation() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    let p0 = state.players[0].id.clone();
    let other_player = PlayerId::from(PLAYER_OTHER);
    place_site(
        &mut state,
        SiteType::City,
        true,
        Some(p0.clone()),
        Some(BasicManaColor::Red),
        vec![p0.clone(), other_player.clone(), other_player],
    );
    state.players[0].flags.insert(PlayerFlags::IS_INTERACTING);
    state.players[0].reputation = 4; // +2 rep
    // 1 own shield (+1) + rep (+2) = +3 bonus; 8 + 3 = 11 (< 12 artifact cost)
    state.players[0].influence_points = 8;
    state.decks.artifact_deck = vec![CardId::from(CARD_RUBY_RING)];

    let legal = enumerate_legal_actions_with_undo(&state, 0, &UndoStack::new());
    assert!(
        !legal
            .actions
            .iter()
            .any(|a| matches!(a, LegalAction::BuyArtifact)),
        "Other players' shield tokens must not count toward effective influence"
    );

    // Direct execution must also reject without mutating influence, flags, deck, or undo
    let mut undo = UndoStack::new();
    undo.save(&state);
    assert_rejected_preserves_state_and_undo(
        &mut state,
        &mut undo,
        &LegalAction::BuyArtifact,
        "Red city BuyArtifact with only 11 effective influence (other players' shields ignored)",
    );

    // Increase raw influence by 1 -> 9 + 2 rep + 1 own shield = 12 (exact)
    state.players[0].influence_points = 9;
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(legal
        .actions
        .iter()
        .any(|a| matches!(a, LegalAction::BuyArtifact)));

    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::BuyArtifact, epoch).unwrap();
    assert_eq!(state.players[0].influence_points, 0);
    assert!(state.players[0]
        .flags
        .contains(PlayerFlags::REPUTATION_BONUS_APPLIED_THIS_TURN));
    assert_eq!(state.players[0].deck[0], CardId::from(CARD_RUBY_RING));
    assert!(state.decks.artifact_deck.is_empty());
    assert!(undo.is_checkpoint_active());
    assert_eq!(undo.depth(), 0);
}

// =========================================================================
// Rejected purchases leave influence, offers, decks, flags, and undo consistent
// =========================================================================

#[test]
fn rejected_city_purchases_preserve_state_and_undo_stack() {
    // 1. Empty artifact deck at Red City (must NOT panic, consume influence, or clear undo)
    {
        let mut state = setup_playing_game(vec![CARD_MARCH]);
        let p0 = state.players[0].id.clone();
        place_site(
            &mut state,
            SiteType::City,
            true,
            Some(p0.clone()),
            Some(BasicManaColor::Red),
            vec![p0],
        );
        state.players[0].flags.insert(PlayerFlags::IS_INTERACTING);
        state.players[0].reputation = 4; // +2 unapplied bonus
        state.players[0].influence_points = 15;
        state.decks.artifact_deck.clear();
        state.decks.artifact_deck_initialized = true;

        let mut undo = UndoStack::new();
        undo.save(&state);

        assert_rejected_preserves_state_and_undo(
            &mut state,
            &mut undo,
            &LegalAction::BuyArtifact,
            "BuyArtifact with empty artifact_deck",
        );
    }

    // 2. Empty AA deck on BuyCityAdvancedActionFromDeck (must NOT consume influence or clear undo)
    {
        let mut state = setup_playing_game(vec![CARD_MARCH]);
        let p0 = state.players[0].id.clone();
        place_site(
            &mut state,
            SiteType::City,
            true,
            Some(p0),
            Some(BasicManaColor::Green),
            vec![],
        );
        state.players[0].flags.insert(PlayerFlags::IS_INTERACTING);
        state.players[0].reputation = 2;
        state.players[0].influence_points = 10;
        state.decks.advanced_action_deck.clear();

        let mut undo = UndoStack::new();
        undo.save(&state);

        assert_rejected_preserves_state_and_undo(
            &mut state,
            &mut undo,
            &LegalAction::BuyCityAdvancedActionFromDeck,
            "BuyCityAdvancedActionFromDeck with empty AA deck",
        );
    }

    // 3. Empty elite unit deck on AddEliteToOffer (must NOT silently consume influence or clear undo)
    {
        let mut state = setup_playing_game(vec![CARD_MARCH]);
        let p0 = state.players[0].id.clone();
        place_site(
            &mut state,
            SiteType::City,
            true,
            Some(p0),
            Some(BasicManaColor::White),
            vec![],
        );
        state.players[0].flags.insert(PlayerFlags::IS_INTERACTING);
        state.players[0].reputation = 2;
        state.players[0].influence_points = 10;
        state.decks.elite_unit_deck.clear();

        let mut undo = UndoStack::new();
        undo.save(&state);

        assert_rejected_preserves_state_and_undo(
            &mut state,
            &mut undo,
            &LegalAction::AddEliteToOffer,
            "AddEliteToOffer with empty elite_unit_deck",
        );
    }

    // 4. Missing offer card / wrong offer index on BuyCityAdvancedAction
    {
        let mut state = setup_playing_game(vec![CARD_MARCH]);
        let p0 = state.players[0].id.clone();
        place_site(
            &mut state,
            SiteType::City,
            true,
            Some(p0),
            Some(BasicManaColor::Green),
            vec![],
        );
        state.players[0].flags.insert(PlayerFlags::IS_INTERACTING);
        state.players[0].reputation = 2;
        state.players[0].influence_points = 10;
        state.offers.advanced_actions = vec![CardId::from(CARD_BLOOD_RAGE)];
        state.decks.advanced_action_deck = vec![CardId::from(CARD_AGILITY)];

        let mut undo = UndoStack::new();
        undo.save(&state);

        assert_rejected_preserves_state_and_undo(
            &mut state,
            &mut undo,
            &LegalAction::BuyCityAdvancedAction {
                card_id: CardId::from(CARD_ICE_BOLT),
                offer_index: 0,
            },
            "BuyCityAdvancedAction missing card from offer",
        );
        assert_rejected_preserves_state_and_undo(
            &mut state,
            &mut undo,
            &LegalAction::BuyCityAdvancedAction {
                card_id: CardId::from(CARD_BLOOD_RAGE),
                offer_index: 1,
            },
            "BuyCityAdvancedAction out-of-range offer_index",
        );
    }

    // 5. Wrong city color blocks cross-color city purchases
    {
        let mut state = setup_playing_game(vec![CARD_MARCH]);
        let p0 = state.players[0].id.clone();
        place_site(
            &mut state,
            SiteType::City,
            true,
            Some(p0),
            Some(BasicManaColor::Blue),
            vec![],
        );
        state.players[0].flags.insert(PlayerFlags::IS_INTERACTING);
        state.players[0].influence_points = 20;
        state.decks.artifact_deck = vec![CardId::from(CARD_RUBY_RING)];
        state.decks.unit_deck = vec![UnitId::from(UNIT_ALTEM_MAGES)];
        state.offers.advanced_actions = vec![CardId::from(CARD_BLOOD_RAGE)];
        state.decks.advanced_action_deck = vec![CardId::from(CARD_AGILITY)];

        let mut undo = UndoStack::new();
        undo.save(&state);

        assert_rejected_preserves_state_and_undo(
            &mut state,
            &mut undo,
            &LegalAction::BuyArtifact,
            "BuyArtifact at Blue City",
        );
        assert_rejected_preserves_state_and_undo(
            &mut state,
            &mut undo,
            &LegalAction::AddEliteToOffer,
            "AddEliteToOffer at Blue City",
        );
        assert_rejected_preserves_state_and_undo(
            &mut state,
            &mut undo,
            &LegalAction::BuyCityAdvancedAction {
                card_id: CardId::from(CARD_BLOOD_RAGE),
                offer_index: 0,
            },
            "BuyCityAdvancedAction at Blue City",
        );
        assert_rejected_preserves_state_and_undo(
            &mut state,
            &mut undo,
            &LegalAction::BuyCityAdvancedActionFromDeck,
            "BuyCityAdvancedActionFromDeck at Blue City",
        );
    }
}

#[test]
fn rejected_spell_and_monastery_purchases_preserve_state_and_undo_stack() {
    // 1. BuySpell: missing mana must NOT deduct influence or apply rep bonus or clear undo
    {
        let mut state = setup_playing_game(vec![CARD_MARCH]);
        let p0 = state.players[0].id.clone();
        place_site(&mut state, SiteType::MageTower, true, Some(p0), None, vec![]);
        state.players[0].flags.insert(PlayerFlags::IS_INTERACTING);
        state.players[0].reputation = 2; // +1 unapplied bonus
        state.players[0].influence_points = 10;
        state.players[0].pure_mana.clear();
        state.players[0].crystals = Crystals::default();
        state.source.dice.clear();
        state.offers.spells = vec![CardId::from(CARD_FIREBALL)];
        state.decks.spell_deck = vec![CardId::from(CARD_SNOWSTORM)];

        let mut undo = UndoStack::new();
        undo.save(&state);

        assert_rejected_preserves_state_and_undo(
            &mut state,
            &mut undo,
            &LegalAction::BuySpell {
                card_id: CardId::from(CARD_FIREBALL),
                offer_index: 0,
                mana_color: BasicManaColor::Red,
            },
            "BuySpell without matching mana",
        );

        // Provide both Red and Blue crystals so mana affordability does not mask
        // the spell-color or offer-membership validations below.
        state.players[0].crystals.red = 1;
        state.players[0].crystals.blue = 1;
        assert_rejected_preserves_state_and_undo(
            &mut state,
            &mut undo,
            &LegalAction::BuySpell {
                card_id: CardId::from(CARD_FIREBALL),
                offer_index: 0,
                mana_color: BasicManaColor::Blue,
            },
            "BuySpell with wrong mana color",
        );
        assert_rejected_preserves_state_and_undo(
            &mut state,
            &mut undo,
            &LegalAction::BuySpell {
                card_id: CardId::from(CARD_SNOWSTORM),
                offer_index: 0,
                mana_color: BasicManaColor::Blue,
            },
            "BuySpell card not in offer",
        );

        state.players[0].influence_points = 5; // 5 + 1 rep = 6 < 7
        assert_rejected_preserves_state_and_undo(
            &mut state,
            &mut undo,
            &LegalAction::BuySpell {
                card_id: CardId::from(CARD_FIREBALL),
                offer_index: 0,
                mana_color: BasicManaColor::Red,
            },
            "BuySpell insufficient influence with unapplied positive rep bonus",
        );

        // Post-combat blocks BuySpell even with enough influence
        state.players[0].influence_points = 10;
        state.players[0]
            .flags
            .insert(PlayerFlags::HAS_COMBATTED_THIS_TURN);
        assert_rejected_preserves_state_and_undo(
            &mut state,
            &mut undo,
            &LegalAction::BuySpell {
                card_id: CardId::from(CARD_FIREBALL),
                offer_index: 0,
                mana_color: BasicManaColor::Red,
            },
            "BuySpell after combat",
        );
    }

    // 2. LearnAdvancedAction: insufficient influence, missing offer, burned monastery
    {
        let mut state = setup_playing_game(vec![CARD_MARCH]);
        let coord = place_site(&mut state, SiteType::Monastery, false, None, None, vec![]);
        state.players[0].flags.insert(PlayerFlags::IS_INTERACTING);
        state.players[0].reputation = -3; // -1 penalty
        state.players[0].influence_points = 6; // effective 5 < 6
        state.offers.monastery_advanced_actions = vec![CardId::from(CARD_CRYSTAL_MASTERY)];

        let mut undo = UndoStack::new();
        undo.save(&state);

        assert_rejected_preserves_state_and_undo(
            &mut state,
            &mut undo,
            &LegalAction::LearnAdvancedAction {
                card_id: CardId::from(CARD_CRYSTAL_MASTERY),
                offer_index: 0,
            },
            "LearnAdvancedAction with negative rep reducing effective influence below 6",
        );

        state.players[0].influence_points = 10;
        assert_rejected_preserves_state_and_undo(
            &mut state,
            &mut undo,
            &LegalAction::LearnAdvancedAction {
                card_id: CardId::from(CARD_POWER_OF_CRYSTALS),
                offer_index: 0,
            },
            "LearnAdvancedAction card missing from monastery offer",
        );

        state
            .map
            .hexes
            .get_mut(&coord.key())
            .unwrap()
            .site
            .as_mut()
            .unwrap()
            .is_burned = true;
        assert_rejected_preserves_state_and_undo(
            &mut state,
            &mut undo,
            &LegalAction::LearnAdvancedAction {
                card_id: CardId::from(CARD_CRYSTAL_MASTERY),
                offer_index: 0,
            },
            "LearnAdvancedAction at burned monastery",
        );
    }
}

#[test]
fn rejected_recruitment_and_healing_preserve_state_and_undo_stack() {
    // 1. RecruitUnit rejections: insufficient influence, missing offer, wrong site,
    //    cost mismatch, command limit, hero/thug exclusion, non-owned keep.
    {
        let mut state = setup_playing_game(vec![CARD_MARCH]);
        place_site(&mut state, SiteType::Village, false, None, None, vec![]);
        state.players[0].flags.insert(PlayerFlags::IS_INTERACTING);
        state.players[0].reputation = 2; // +1 bonus
        state.players[0].influence_points = 2; // effective 3 < 4 (peasants)
        state.offers.units = vec![
            UnitId::from(UNIT_PEASANTS),
            UnitId::from(UNIT_UTEM_SWORDSMEN),
        ];

        let mut undo = UndoStack::new();
        let saved_state = serde_json::to_value(&state).expect("serialize saved state");
        undo.save(&state);

        assert_rejected_preserves_state_and_undo(
            &mut state,
            &mut undo,
            &LegalAction::RecruitUnit {
                unit_id: UnitId::from(UNIT_PEASANTS),
                offer_index: 0,
                influence_cost: 4,
                use_bonds_of_loyalty: false,
                discount_reputation_penalty: 0,
                mana_color: None,
            },
            "RecruitUnit insufficient influence",
        );

        state.players[0].influence_points = 10;
        assert_rejected_preserves_state_and_undo(
            &mut state,
            &mut undo,
            &LegalAction::RecruitUnit {
                unit_id: UnitId::from(UNIT_PEASANTS),
                offer_index: 0,
                influence_cost: 1, // forged discount
                use_bonds_of_loyalty: false,
                discount_reputation_penalty: 0,
                mana_color: None,
            },
            "RecruitUnit forged influence_cost mismatch",
        );
        assert_rejected_preserves_state_and_undo(
            &mut state,
            &mut undo,
            &LegalAction::RecruitUnit {
                unit_id: UnitId::from(UNIT_FORESTERS),
                offer_index: 0,
                influence_cost: 5,
                use_bonds_of_loyalty: false,
                discount_reputation_penalty: 0,
                mana_color: None,
            },
            "RecruitUnit missing from offer",
        );
        assert_rejected_preserves_state_and_undo(
            &mut state,
            &mut undo,
            &LegalAction::RecruitUnit {
                unit_id: UnitId::from(UNIT_UTEM_SWORDSMEN),
                offer_index: 1,
                influence_cost: 6,
                use_bonds_of_loyalty: false,
                discount_reputation_penalty: 0,
                mana_color: None,
            },
            "RecruitUnit not available at Village",
        );

        // Hero/Thug exclusion
        state.offers.units.push(UnitId::from(UNIT_THUGS));
        state.players[0]
            .units_recruited_this_interaction
            .push(UnitId::from(UNIT_HERO_BLUE));
        assert_rejected_preserves_state_and_undo(
            &mut state,
            &mut undo,
            &LegalAction::RecruitUnit {
                unit_id: UnitId::from(UNIT_THUGS),
                offer_index: 2,
                influence_cost: 7,
                use_bonds_of_loyalty: false,
                discount_reputation_penalty: 0,
                mana_color: None,
            },
            "RecruitUnit violates hero/thug exclusion",
        );
        state.players[0].units_recruited_this_interaction.clear();

        // Command limit reached (level 1 has 1 slot)
        state.players[0]
            .units
            .push(make_unit(INSTANCE_EXISTING, UNIT_PEASANTS, 1, false));
        assert_rejected_preserves_state_and_undo(
            &mut state,
            &mut undo,
            &LegalAction::RecruitUnit {
                unit_id: UnitId::from(UNIT_PEASANTS),
                offer_index: 0,
                influence_cost: 4,
                use_bonds_of_loyalty: false,
                discount_reputation_penalty: 0,
                mana_color: None,
            },
            "RecruitUnit at command limit",
        );
        state.players[0].units.clear();

        // Non-owned Keep blocks recruitment
        place_site(
            &mut state,
            SiteType::Keep,
            true,
            Some(PlayerId::from(PLAYER_OTHER)),
            None,
            vec![],
        );
        assert_rejected_preserves_state_and_undo(
            &mut state,
            &mut undo,
            &LegalAction::RecruitUnit {
                unit_id: UnitId::from(UNIT_UTEM_SWORDSMEN),
                offer_index: 1,
                influence_cost: 6,
                use_bonds_of_loyalty: false,
                discount_reputation_penalty: 0,
                mana_color: None,
            },
            "RecruitUnit at Keep owned by another player",
        );

        // Undo snapshot saved before all rejected attempts is still intact and usable
        assert_eq!(undo.depth(), 1);
        assert!(undo.restore_preserving_epoch(&mut state));
        assert_eq!(
            serde_json::to_value(&state).expect("serialize restored state"),
            saved_state
        );
    }

    // 2. InteractSite & HealUnitAtSite rejections keep undo stack intact
    {
        let mut state = setup_playing_game(vec![CARD_WOUND, CARD_MARCH]);
        place_site(&mut state, SiteType::Village, false, None, None, vec![]);
        state.players[0].flags.insert(PlayerFlags::IS_INTERACTING);
        state.players[0].reputation = -2; // -1 penalty
        state.players[0].influence_points = 3; // effective 2 < 3
        state.players[0]
            .units
            .push(make_unit(INSTANCE_WOUNDED, UNIT_PEASANTS, 1, true));

        let mut undo = UndoStack::new();
        undo.save(&state);

        assert_rejected_preserves_state_and_undo(
            &mut state,
            &mut undo,
            &LegalAction::InteractSite { healing: 1 },
            "InteractSite insufficient influence with negative rep",
        );
        assert_rejected_preserves_state_and_undo(
            &mut state,
            &mut undo,
            &LegalAction::HealUnitAtSite {
                unit_instance_id: UnitInstanceId::from(INSTANCE_WOUNDED),
            },
            "HealUnitAtSite insufficient influence with negative rep",
        );
    }
}

#[test]
fn thugs_negative_rep_execution_matches_enumerated_cost_and_leaves_zero_influence() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    place_site(&mut state, SiteType::Village, false, None, None, vec![]);
    state.players[0].flags.insert(PlayerFlags::IS_INTERACTING);
    state.players[0].reputation = -5; // bonus -3, reversed +3
    state.players[0].influence_points = 2; // reversed effective = 5 == Thugs base 5
    state.offers.units = vec![UnitId::from(UNIT_THUGS)];

    let mut undo = UndoStack::new();
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let recruit = legal
        .actions
        .iter()
        .find(|a| matches!(a, LegalAction::RecruitUnit { .. }))
        .cloned()
        .expect("Thugs should be recruitable at rep -5, influence 2");
    assert_eq!(
        recruit,
        LegalAction::RecruitUnit {
            unit_id: UnitId::from(UNIT_THUGS),
            offer_index: 0,
            influence_cost: 0,
            use_bonds_of_loyalty: false,
            discount_reputation_penalty: 0,
            mana_color: None,
        }
    );

    apply_legal_action(&mut state, &mut undo, 0, &recruit, legal.epoch).unwrap();
    assert_eq!(state.players[0].influence_points, 0);
    assert!(state.players[0]
        .flags
        .contains(PlayerFlags::REPUTATION_BONUS_APPLIED_THIS_TURN));
    assert_eq!(state.players[0].units.len(), 1);
    assert_eq!(state.players[0].units[0].unit_id, UnitId::from(UNIT_THUGS));
    assert!(state.offers.units.is_empty());
}

// =========================================================================
// Charm RecruitDiscount modifier application & consumption (#1748)
// =========================================================================

#[test]
fn charm_basic_discount_applies_to_first_recruit_and_is_consumed() {
    let mut state = setup_playing_game(vec![CARD_CHARM]);
    place_site(&mut state, SiteType::Village, false, None, None, vec![]);
    state.players[0].level = 3; // 2 command slots
    state.players[0].reputation = 0;
    state.players[0].influence_points = 0;
    state.players[0].pure_mana.push(ManaToken {
        color: ManaColor::White,
        source: ManaTokenSource::Effect,
        cannot_power_spells: false,
    });
    state.players[0].flags.insert(PlayerFlags::IS_INTERACTING);
    state.offers.units = vec![UnitId::from(UNIT_PEASANTS), UnitId::from(UNIT_FORESTERS)];

    let mut undo = UndoStack::new();

    // Cast Charm basic (+4 Influence + choice of crystal or RecruitDiscount(3))
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_CHARM),
        },
        epoch,
    )
    .unwrap();
    assert_eq!(state.players[0].influence_points, 4);

    // Choose option 4: RecruitDiscount { discount: 3, reputation_change: 0 }
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ResolveChoice { choice_index: 4 },
        epoch,
    )
    .unwrap();
    assert_eq!(
        state
            .active_modifiers
            .iter()
            .filter(|m| matches!(
                m.effect,
                mk_types::modifier::ModifierEffect::RecruitDiscount { discount: 3, .. }
            ))
            .count(),
        1,
        "Charm should install one RecruitDiscount(3) modifier"
    );

    // Peasants (base 4) should enumerate at cost 1 (4 - 3), Foresters (base 5) at cost 2 (5 - 3).
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(
        legal.actions.contains(&LegalAction::RecruitUnit {
            unit_id: UnitId::from(UNIT_PEASANTS),
            offer_index: 0,
            influence_cost: 1,
            use_bonds_of_loyalty: false,
            discount_reputation_penalty: 0,
            mana_color: None,
        }),
        "Peasants should enumerate at discounted cost 1, got {:?}",
        legal.actions
    );
    assert!(
        legal.actions.contains(&LegalAction::RecruitUnit {
            unit_id: UnitId::from(UNIT_FORESTERS),
            offer_index: 1,
            influence_cost: 2,
            use_bonds_of_loyalty: false,
            discount_reputation_penalty: 0,
            mana_color: None,
        }),
        "Foresters should enumerate at discounted cost 2, got {:?}",
        legal.actions
    );

    // Recruit Peasants -> leaves 3 Influence and consumes the RecruitDiscount modifier.
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::RecruitUnit {
            unit_id: UnitId::from(UNIT_PEASANTS),
            offer_index: 0,
            influence_cost: 1,
            use_bonds_of_loyalty: false,
            discount_reputation_penalty: 0,
            mana_color: None,
        },
        legal.epoch,
    )
    .unwrap();
    assert_eq!(state.players[0].influence_points, 3);
    assert!(
        !state.active_modifiers.iter().any(|m| matches!(
            m.effect,
            mk_types::modifier::ModifierEffect::RecruitDiscount { .. }
        )),
        "RecruitDiscount must be consumed after recruiting Peasants"
    );

    // With 3 Influence left and discount consumed, Foresters (cost 5) is unaffordable
    // and validates only at full cost 5.
    let legal_after = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(
        !legal_after.actions.iter().any(|a| matches!(
            a,
            LegalAction::RecruitUnit { unit_id, .. } if unit_id.as_str() == UNIT_FORESTERS
        )),
        "Foresters should be unaffordable at full cost 5 with 3 Influence"
    );
    state.players[0].influence_points = 5;
    let legal_full = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(
        legal_full.actions.contains(&LegalAction::RecruitUnit {
            unit_id: UnitId::from(UNIT_FORESTERS),
            offer_index: 0,
            influence_cost: 5,
            use_bonds_of_loyalty: false,
            discount_reputation_penalty: 0,
            mana_color: None,
        }),
        "Foresters should enumerate at full cost 5 after discount was consumed"
    );
}

const TEST_CHARM_DISCOUNT_MOD: &str = "test_charm_discount";

fn push_recruit_discount(state: &mut GameState, player_idx: usize, discount: u32, rep_change: i32) {
    let player_id = state.players[player_idx].id.clone();
    crate::modifiers::push_modifier(
        state,
        player_idx,
        TEST_CHARM_DISCOUNT_MOD,
        ModifierSource::Card {
            card_id: CardId::from(CARD_CHARM),
            player_id,
        },
        ModifierDuration::Turn,
        ModifierScope::SelfScope,
        ModifierEffect::RecruitDiscount {
            discount,
            reputation_change: rep_change,
        },
    );
}

fn count_recruit_discounts(state: &GameState) -> usize {
    state
        .active_modifiers
        .iter()
        .filter(|m| matches!(m.effect, ModifierEffect::RecruitDiscount { .. }))
        .count()
}

#[test]
fn recruit_discount_drops_cost_to_zero_with_zero_influence() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    place_site(&mut state, SiteType::Village, false, None, None, vec![]);
    state.players[0].reputation = 0;
    state.players[0].influence_points = 0;
    state.players[0].flags.insert(PlayerFlags::IS_INTERACTING);
    state.offers.units = vec![UnitId::from(UNIT_HERBALIST)]; // base cost 3
    push_recruit_discount(&mut state, 0, 3, 0);

    let mut undo = UndoStack::new();
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let expected = LegalAction::RecruitUnit {
        unit_id: UnitId::from(UNIT_HERBALIST),
        offer_index: 0,
        influence_cost: 0,
        use_bonds_of_loyalty: false,
        discount_reputation_penalty: 0,
        mana_color: None,
    };
    assert!(legal.actions.contains(&expected));

    apply_legal_action(&mut state, &mut undo, 0, &expected, legal.epoch).unwrap();
    assert_eq!(state.players[0].influence_points, 0);
    assert_eq!(state.players[0].units.len(), 1);
    assert_eq!(count_recruit_discounts(&state), 0);
}

#[test]
fn recruit_discount_bonds_of_loyalty_preservation_and_consumption() {
    // Part A: Peasants (cost 4) in Bonds slot -> 4 - 5 = 0 pre-discount -> Charm preserved.
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    state.players[0].hero = Hero::Norowas;
    state.players[0]
        .skills
        .push(SkillId::from(SKILL_NOROWAS_BONDS_OF_LOYALTY));
    state.players[0].level = 1; // 1 normal + 1 Bonds slot
    state.players[0].reputation = 0;
    state.players[0].influence_points = 2;
    state.players[0].flags.insert(PlayerFlags::IS_INTERACTING);
    place_site(&mut state, SiteType::Village, false, None, None, vec![]);
    state.offers.units = vec![UnitId::from(UNIT_PEASANTS), UnitId::from(UNIT_FORESTERS)];
    push_recruit_discount(&mut state, 0, 3, 0);

    let mut undo = UndoStack::new();
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let bonds_peasants = LegalAction::RecruitUnit {
        unit_id: UnitId::from(UNIT_PEASANTS),
        offer_index: 0,
        influence_cost: 0,
        use_bonds_of_loyalty: true,
        discount_reputation_penalty: 0,
        mana_color: None,
    };
    assert!(legal.actions.contains(&bonds_peasants));
    apply_legal_action(&mut state, &mut undo, 0, &bonds_peasants, legal.epoch).unwrap();
    assert_eq!(
        count_recruit_discounts(&state),
        1,
        "Bonds recruit already at cost 0 must not consume RecruitDiscount"
    );

    // Second recruit uses the preserved Charm discount: Foresters (5 - 3 = 2).
    let legal2 = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let normal_foresters = LegalAction::RecruitUnit {
        unit_id: UnitId::from(UNIT_FORESTERS),
        offer_index: 0,
        influence_cost: 2,
        use_bonds_of_loyalty: false,
        discount_reputation_penalty: 0,
        mana_color: None,
    };
    assert!(legal2.actions.contains(&normal_foresters));
    apply_legal_action(&mut state, &mut undo, 0, &normal_foresters, legal2.epoch).unwrap();
    assert_eq!(count_recruit_discounts(&state), 0);
    assert_eq!(state.players[0].influence_points, 0);

    // Part B: Guardian Golems (cost 7) in Bonds slot -> 7 - 5 = 2 pre-discount -> Charm reduces to 0 and is consumed.
    let mut state_b = setup_playing_game(vec![CARD_MARCH]);
    state_b.players[0].hero = Hero::Norowas;
    state_b.players[0]
        .skills
        .push(SkillId::from(SKILL_NOROWAS_BONDS_OF_LOYALTY));
    state_b.players[0].level = 1;
    state_b.players[0].reputation = 0;
    state_b.players[0].influence_points = 0;
    state_b.players[0].flags.insert(PlayerFlags::IS_INTERACTING);
    let pid = state_b.players[0].id.clone();
    place_site(&mut state_b, SiteType::Keep, true, Some(pid.clone()), None, vec![pid]);
    state_b.offers.units = vec![UnitId::from(UNIT_GUARDIAN_GOLEMS)];
    push_recruit_discount(&mut state_b, 0, 3, 0);

    let mut undo_b = UndoStack::new();
    let legal_b = enumerate_legal_actions_with_undo(&state_b, 0, &undo_b);
    let bonds_golems = LegalAction::RecruitUnit {
        unit_id: UnitId::from(UNIT_GUARDIAN_GOLEMS),
        offer_index: 0,
        influence_cost: 0,
        use_bonds_of_loyalty: true,
        discount_reputation_penalty: 0,
        mana_color: None,
    };
    assert!(legal_b.actions.contains(&bonds_golems));
    apply_legal_action(&mut state_b, &mut undo_b, 0, &bonds_golems, legal_b.epoch).unwrap();
    assert_eq!(
        count_recruit_discounts(&state_b),
        0,
        "Bonds recruit with pre-discount cost > 0 must apply and consume RecruitDiscount"
    );
}

#[test]
fn recruit_discount_undo_restores_modifier_and_discounted_action() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    place_site(&mut state, SiteType::Village, false, None, None, vec![]);
    state.players[0].reputation = 0;
    state.players[0].influence_points = 1;
    state.players[0].flags.insert(PlayerFlags::IS_INTERACTING);
    state.offers.units = vec![UnitId::from(UNIT_PEASANTS)]; // 4 - 3 = 1
    push_recruit_discount(&mut state, 0, 3, 0);

    let mut undo = UndoStack::new();
    let discounted = LegalAction::RecruitUnit {
        unit_id: UnitId::from(UNIT_PEASANTS),
        offer_index: 0,
        influence_cost: 1,
        use_bonds_of_loyalty: false,
        discount_reputation_penalty: 0,
        mana_color: None,
    };
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &discounted, epoch).unwrap();
    assert_eq!(count_recruit_discounts(&state), 0);

    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::Undo, epoch).unwrap();
    assert_eq!(count_recruit_discounts(&state), 1);
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(legal.actions.contains(&discounted));
}

#[test]
fn recruit_discount_stacks_after_camp_surcharge_and_rep_deltas_and_applies_rep_change() {
    // Refugee Camp +3 surcharge on Altem Mages (base 12) -> 15 - 3 = 12 (no underflow).
    let mut state_camp = setup_playing_game(vec![CARD_MARCH]);
    state_camp.players[0].reputation = 0;
    state_camp.players[0].influence_points = 12;
    state_camp.players[0].flags.insert(PlayerFlags::IS_INTERACTING);
    place_site(&mut state_camp, SiteType::RefugeeCamp, false, None, None, vec![]);
    state_camp.offers.units = vec![UnitId::from(UNIT_ALTEM_MAGES)];
    push_recruit_discount(&mut state_camp, 0, 3, 0);
    let camp_cost = crate::commerce::compute_unit_recruit_cost(
        &state_camp,
        0,
        state_camp
            .map
            .hexes
            .get(&state_camp.players[0].position.unwrap().key())
            .unwrap()
            .site
            .as_ref()
            .unwrap(),
        RecruitSite::Camp,
        mk_data::units::get_unit(UNIT_ALTEM_MAGES).unwrap(),
        state_camp.players[0].influence_points,
        false,
    );
    assert_eq!(camp_cost, 12);

    // Thugs (base 5) with rep +2 (blanket +1, reversed rep_delta +2) -> 7 - 3 = 4.
    // Heroes (base 9) with rep +2 (blanket +1, hero delta -1) -> 8 - 3 = 5.
    let mut state_rep = setup_playing_game(vec![CARD_MARCH]);
    place_site(&mut state_rep, SiteType::Village, false, None, None, vec![]);
    state_rep.players[0].reputation = 2;
    state_rep.players[0].influence_points = 10; // effective 11
    state_rep.players[0].flags.insert(PlayerFlags::IS_INTERACTING);
    state_rep.offers.units = vec![UnitId::from(UNIT_THUGS), UnitId::from(UNIT_HERO_BLUE)];
    push_recruit_discount(&mut state_rep, 0, 3, -1); // synthetic non-zero reputation_change

    let mut undo = UndoStack::new();
    let legal = enumerate_legal_actions_with_undo(&state_rep, 0, &undo);
    let thugs_action = LegalAction::RecruitUnit {
        unit_id: UnitId::from(UNIT_THUGS),
        offer_index: 0,
        influence_cost: 4,
        use_bonds_of_loyalty: false,
        discount_reputation_penalty: -1,
        mana_color: None,
    };
    let hero_action = LegalAction::RecruitUnit {
        unit_id: UnitId::from(UNIT_HERO_BLUE),
        offer_index: 1,
        influence_cost: 5,
        use_bonds_of_loyalty: false,
        discount_reputation_penalty: -1,
        mana_color: None,
    };
    assert!(legal.actions.contains(&thugs_action), "got {:?}", legal.actions);
    assert!(legal.actions.contains(&hero_action), "got {:?}", legal.actions);

    apply_legal_action(&mut state_rep, &mut undo, 0, &thugs_action, legal.epoch).unwrap();
    assert_eq!(
        state_rep.players[0].reputation, 1,
        "synthetic non-zero reputation_change (-1) must apply on consumption"
    );
    assert_eq!(count_recruit_discounts(&state_rep), 0);
}

#[test]
fn recruit_discount_not_consumed_by_free_recruit() {
    let mut state = setup_playing_game(vec![CARD_CALL_TO_ARMS]);
    place_site(&mut state, SiteType::Village, false, None, None, vec![]);
    state.players[0].reputation = 0;
    state.players[0].flags.insert(PlayerFlags::IS_INTERACTING);
    state.players[0].pure_mana.push(ManaToken {
        color: ManaColor::White,
        source: ManaTokenSource::Effect,
        cannot_power_spells: false,
    });
    state.players[0].pure_mana.push(ManaToken {
        color: ManaColor::Black,
        source: ManaTokenSource::Effect,
        cannot_power_spells: false,
    });
    state.time_of_day = TimeOfDay::Night;
    state.offers.units = vec![UnitId::from(UNIT_PEASANTS)];
    push_recruit_discount(&mut state, 0, 3, 0);

    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardPowered {
            hand_index: 0,
            card_id: CardId::from(CARD_CALL_TO_ARMS),
            mana_color: Some(BasicManaColor::White),
        },
        epoch,
    )
    .unwrap();

    assert_eq!(state.players[0].units.len(), 1);
    assert_eq!(
        count_recruit_discounts(&state),
        1,
        "FreeRecruit must not consume RecruitDiscount"
    );
}

#[test]
fn recruit_discount_consumes_only_first_positive_modifier() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    place_site(&mut state, SiteType::Village, false, None, None, vec![]);
    state.players[0].level = 3; // 2 command slots
    state.players[0].reputation = 0;
    state.players[0].influence_points = 5;
    state.players[0].flags.insert(PlayerFlags::IS_INTERACTING);
    state.offers.units = vec![UnitId::from(UNIT_PEASANTS), UnitId::from(UNIT_FORESTERS)];

    push_recruit_discount(&mut state, 0, 0, 0); // skipped
    push_recruit_discount(&mut state, 0, 3, 0); // consumed first
    push_recruit_discount(&mut state, 0, 2, 0); // preserved for second recruit

    let mut undo = UndoStack::new();
    let first = LegalAction::RecruitUnit {
        unit_id: UnitId::from(UNIT_PEASANTS),
        offer_index: 0,
        influence_cost: 1, // 4 - 3
        use_bonds_of_loyalty: false,
        discount_reputation_penalty: 0,
        mana_color: None,
    };
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &first, epoch).unwrap();
    assert_eq!(count_recruit_discounts(&state), 2);

    let second = LegalAction::RecruitUnit {
        unit_id: UnitId::from(UNIT_FORESTERS),
        offer_index: 0,
        influence_cost: 3, // 5 - 2
        use_bonds_of_loyalty: false,
        discount_reputation_penalty: 0,
        mana_color: None,
    };
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(legal.actions.contains(&second));
    apply_legal_action(&mut state, &mut undo, 0, &second, legal.epoch).unwrap();
    assert_eq!(state.players[0].influence_points, 1);
    assert_eq!(count_recruit_discounts(&state), 1); // only the 0-discount entry remains
}

#[test]
fn recruit_discount_expires_at_end_of_turn() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    state.players[0]
        .flags
        .insert(PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN);
    state.players[0]
        .flags
        .insert(PlayerFlags::HAS_TAKEN_ACTION_THIS_TURN);
    push_recruit_discount(&mut state, 0, 3, 0);
    assert_eq!(count_recruit_discounts(&state), 1);

    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndTurn, epoch).unwrap();
    assert_eq!(count_recruit_discounts(&state), 0);
}

// =========================================================================
// Krang Ruthless Coercion (#1787)
// =========================================================================

fn push_spent_unit(state: &mut GameState, player_idx: usize, inst: &str, unit_id: &str, level: u8) {
    let mut unit = crate::make_unit(inst, unit_id, level, false);
    unit.state = UnitState::Spent;
    state.players[player_idx].units.push(unit);
}

#[test]
fn ruthless_coercion_basic_offers_optional_full_and_penalizing_discount_recruit() {
    // Player at Rep 0 has 3 Influence, plays Basic (+2 Influence -> 5, RecruitDiscount(2, -1)).
    // Foresters cost 5: BOTH cost-5 (0 Rep) and cost-3 (-1 Rep) must be enumerated.
    let mut state = setup_playing_game(vec![CARD_KRANG_RUTHLESS_COERCION, CARD_MARCH]);
    state.players[0].hero = Hero::Krang;
    state.players[0].level = 3; // 2 command slots
    state.players[0].reputation = 0;
    state.players[0].influence_points = 3;
    state.players[0].flags.insert(PlayerFlags::IS_INTERACTING);
    place_site(&mut state, SiteType::Village, false, None, None, vec![]);
    state.offers.units = vec![UnitId::from(UNIT_FORESTERS), UnitId::from(UNIT_PEASANTS)];

    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_KRANG_RUTHLESS_COERCION),
        },
        epoch,
    )
    .unwrap();
    assert_eq!(state.players[0].influence_points, 5);
    assert_eq!(state.players[0].reputation, 0);
    assert_eq!(count_recruit_discounts(&state), 1);

    let full_foresters = LegalAction::RecruitUnit {
        unit_id: UnitId::from(UNIT_FORESTERS),
        offer_index: 0,
        influence_cost: 5,
        use_bonds_of_loyalty: false,
        discount_reputation_penalty: 0,
        mana_color: None,
    };
    let disc_foresters = LegalAction::RecruitUnit {
        unit_id: UnitId::from(UNIT_FORESTERS),
        offer_index: 0,
        influence_cost: 3,
        use_bonds_of_loyalty: false,
        discount_reputation_penalty: -1,
        mana_color: None,
    };
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(legal.actions.contains(&full_foresters), "got {:?}", legal.actions);
    assert!(legal.actions.contains(&disc_foresters), "got {:?}", legal.actions);

    // Branch A: Pick full-price -> keeps Rep 0 and preserves discount modifier.
    let mut state_full = state.clone();
    let mut undo_full = undo.clone();
    apply_legal_action(&mut state_full, &mut undo_full, 0, &full_foresters, legal.epoch).unwrap();
    assert_eq!(state_full.players[0].influence_points, 0);
    assert_eq!(state_full.players[0].reputation, 0);
    assert_eq!(count_recruit_discounts(&state_full), 1);

    // Branch B: Forged discounted cost with 0 Rep penalty must be rejected without mutation.
    let mut state_forged = state.clone();
    let mut undo_forged = undo.clone();
    let forged = LegalAction::RecruitUnit {
        unit_id: UnitId::from(UNIT_FORESTERS),
        offer_index: 0,
        influence_cost: 3,
        use_bonds_of_loyalty: false,
        discount_reputation_penalty: 0,
        mana_color: None,
    };
    let undo_depth_before = undo_forged.depth();
    assert!(apply_legal_action(
        &mut state_forged,
        &mut undo_forged,
        0,
        &forged,
        legal.epoch
    )
    .is_err());
    assert_eq!(state_forged.players[0].influence_points, 5);
    assert_eq!(state_forged.players[0].reputation, 0);
    assert_eq!(count_recruit_discounts(&state_forged), 1);
    assert_eq!(undo_forged.depth(), undo_depth_before);

    // Branch C: Pick discounted -> consumes modifier, pays 3 (not 4! -1 Rep applies AFTER cost), sets Rep -1.
    let mut state_disc = state.clone();
    let mut undo_disc = undo.clone();
    apply_legal_action(&mut state_disc, &mut undo_disc, 0, &disc_foresters, legal.epoch).unwrap();
    assert_eq!(state_disc.players[0].influence_points, 2);
    assert_eq!(state_disc.players[0].reputation, -1);
    assert_eq!(count_recruit_discounts(&state_disc), 0);

    // Branch C: End turn without recruiting -> 0 Rep loss and modifier expires.
    let mut state_end = state;
    let mut undo_end = undo;
    state_end.players[0]
        .flags
        .insert(PlayerFlags::HAS_TAKEN_ACTION_THIS_TURN);
    let epoch = state_end.action_epoch;
    apply_legal_action(&mut state_end, &mut undo_end, 0, &LegalAction::EndTurn, epoch).unwrap();
    assert_eq!(state_end.players[0].reputation, 0);
    assert_eq!(count_recruit_discounts(&state_end), 0);
}

#[test]
fn ruthless_coercion_basic_only_discounted_when_short_and_skipped_at_cost_zero() {
    // Player with 4 Influence at Rep 0 recruiting Foresters (cost 5): only cost-3 (-1 Rep) is enumerated.
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    state.players[0].reputation = 0;
    state.players[0].influence_points = 4;
    state.players[0].flags.insert(PlayerFlags::IS_INTERACTING);
    place_site(&mut state, SiteType::Village, false, None, None, vec![]);
    state.offers.units = vec![UnitId::from(UNIT_FORESTERS)];
    push_recruit_discount(&mut state, 0, 2, -1);

    let undo = UndoStack::new();
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let foresters_actions: Vec<_> = legal
        .actions
        .iter()
        .filter(|a| matches!(a, LegalAction::RecruitUnit { unit_id, .. } if unit_id.as_str() == UNIT_FORESTERS))
        .collect();
    assert_eq!(
        foresters_actions,
        vec![&LegalAction::RecruitUnit {
            unit_id: UnitId::from(UNIT_FORESTERS),
            offer_index: 0,
            influence_cost: 3,
            use_bonds_of_loyalty: false,
            discount_reputation_penalty: -1,
            mana_color: None,
        }]
    );

    // Bonds of Loyalty dropping cost to 0: NO penalizing-discount action emitted.
    let mut state_bonds = setup_playing_game(vec![CARD_MARCH]);
    state_bonds.players[0].hero = Hero::Norowas;
    state_bonds.players[0]
        .skills
        .push(SkillId::from(SKILL_NOROWAS_BONDS_OF_LOYALTY));
    state_bonds.players[0].level = 1;
    state_bonds.players[0].reputation = 0;
    state_bonds.players[0].influence_points = 0;
    state_bonds.players[0].flags.insert(PlayerFlags::IS_INTERACTING);
    place_site(&mut state_bonds, SiteType::Village, false, None, None, vec![]);
    state_bonds.offers.units = vec![UnitId::from(UNIT_PEASANTS)]; // base 4 - 5 = 0
    push_recruit_discount(&mut state_bonds, 0, 2, -1);

    let legal_bonds = enumerate_legal_actions_with_undo(&state_bonds, 0, &undo);
    let peasants_actions: Vec<_> = legal_bonds
        .actions
        .iter()
        .filter(|a| matches!(a, LegalAction::RecruitUnit { unit_id, .. } if unit_id.as_str() == UNIT_PEASANTS))
        .collect();
    assert_eq!(
        peasants_actions,
        vec![&LegalAction::RecruitUnit {
            unit_id: UnitId::from(UNIT_PEASANTS),
            offer_index: 0,
            influence_cost: 0,
            use_bonds_of_loyalty: true,
            discount_reputation_penalty: 0,
            mana_color: None,
        }]
    );
}

#[test]
fn ruthless_coercion_discount_dominated_by_charm_regardless_of_order() {
    for charm_first in [true, false] {
        let mut state = setup_playing_game(vec![CARD_MARCH]);
        state.players[0].reputation = 0;
        state.players[0].influence_points = 5;
        state.players[0].flags.insert(PlayerFlags::IS_INTERACTING);
        place_site(&mut state, SiteType::Village, false, None, None, vec![]);
        state.offers.units = vec![UnitId::from(UNIT_FORESTERS)]; // base 5
        if charm_first {
            push_recruit_discount(&mut state, 0, 3, 0);
            push_recruit_discount(&mut state, 0, 2, -1);
        } else {
            push_recruit_discount(&mut state, 0, 2, -1);
            push_recruit_discount(&mut state, 0, 3, 0);
        }

        let undo = UndoStack::new();
        let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
        let foresters_actions: Vec<_> = legal
            .actions
            .iter()
            .filter(|a| matches!(a, LegalAction::RecruitUnit { unit_id, .. } if unit_id.as_str() == UNIT_FORESTERS))
            .collect();
        assert_eq!(
            foresters_actions,
            vec![&LegalAction::RecruitUnit {
                unit_id: UnitId::from(UNIT_FORESTERS),
                offer_index: 0,
                influence_cost: 2,
                use_bonds_of_loyalty: false,
                discount_reputation_penalty: 0,
                mana_color: None,
            }],
            "charm_first={charm_first}"
        );
    }
}

#[test]
fn ruthless_coercion_powered_ready_loop_and_labels() {
    // Outside interaction with 1 spent Lv I + 1 spent Lv II unit:
    // Grants 6 Inf, -1 Rep -> prompts [Done, Lv I (2), Lv II (4)] -> ready Lv II (2 left)
    // -> prompts [Done, Lv I (2)] -> ready Lv I (0 left) -> finishes cleanly.
    let mut state = setup_playing_game(vec![CARD_KRANG_RUTHLESS_COERCION]);
    state.players[0].hero = Hero::Krang;
    state.players[0].reputation = 0;
    state.source.dice.clear();
    state.players[0].pure_mana.push(ManaToken {
        color: ManaColor::Red,
        source: ManaTokenSource::Effect,
        cannot_power_spells: false,
    });
    push_spent_unit(&mut state, 0, "u_lv1", UNIT_PEASANTS, 1);
    push_spent_unit(&mut state, 0, "u_lv2", UNIT_UTEM_GUARDSMEN, 2);

    let mut undo = UndoStack::new();
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let play = LegalAction::PlayCardPowered {
        hand_index: 0,
        card_id: CardId::from(CARD_KRANG_RUTHLESS_COERCION),
        mana_color: Some(BasicManaColor::Red),
    };
    assert!(legal.actions.contains(&play));
    apply_legal_action(&mut state, &mut undo, 0, &play, legal.epoch).unwrap();

    assert_eq!(state.players[0].influence_points, 6);
    assert_eq!(state.players[0].reputation, -1);

    let Some(mk_types::pending::ActivePending::Choice(ref choice)) = state.players[0].pending.active
    else {
        panic!("expected ReadyUnitsForInfluenceSelect choice");
    };
    assert_eq!(choice.options.len(), 3);
    assert_eq!(
        crate::choice_description::describe_choice_resolution(&choice.resolution, 0, &state, 0),
        Some("Done".to_string())
    );
    assert_eq!(
        crate::choice_description::describe_choice_resolution(&choice.resolution, 1, &state, 0),
        Some(format!("Ready {UNIT_PEASANTS} (2 Influence)"))
    );
    assert_eq!(
        crate::choice_description::describe_choice_resolution(&choice.resolution, 2, &state, 0),
        Some(format!("Ready {UNIT_UTEM_GUARDSMEN} (4 Influence)"))
    );

    // Ready Lv II unit (index 2, costs 4 Influence -> 2 left)
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ResolveChoice { choice_index: 2 },
        epoch,
    )
    .unwrap();
    assert_eq!(state.players[0].influence_points, 2);
    assert_eq!(state.players[0].units[1].state, UnitState::Ready);
    assert_eq!(state.players[0].units[0].state, UnitState::Spent);

    // Must still prompt [Done, Lv I (2)]
    let Some(mk_types::pending::ActivePending::Choice(ref choice2)) =
        state.players[0].pending.active
    else {
        panic!("expected second ReadyUnitsForInfluenceSelect choice");
    };
    assert_eq!(choice2.options.len(), 2);

    // Ready Lv I unit (index 1, costs 2 Influence -> 0 left) -> loop finishes cleanly
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ResolveChoice { choice_index: 1 },
        epoch,
    )
    .unwrap();
    assert_eq!(state.players[0].influence_points, 0);
    assert_eq!(state.players[0].units[0].state, UnitState::Ready);
    assert!(state.players[0].pending.active.is_none());
}

#[test]
fn ruthless_coercion_powered_single_unit_offers_done_and_keeps_influence() {
    let mut state = setup_playing_game(vec![CARD_KRANG_RUTHLESS_COERCION]);
    state.players[0].hero = Hero::Krang;
    state.players[0].flags.insert(PlayerFlags::IS_INTERACTING);
    state.source.dice.clear();
    state.players[0].pure_mana.push(ManaToken {
        color: ManaColor::Red,
        source: ManaTokenSource::Effect,
        cannot_power_spells: false,
    });
    push_spent_unit(&mut state, 0, "u_lv2", UNIT_UTEM_GUARDSMEN, 2);

    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardPowered {
            hand_index: 0,
            card_id: CardId::from(CARD_KRANG_RUTHLESS_COERCION),
            mana_color: Some(BasicManaColor::Red),
        },
        epoch,
    )
    .unwrap();

    // Must NOT auto-ready even with 1 eligible unit: offers [Done, Lv II (4)].
    let Some(mk_types::pending::ActivePending::Choice(ref choice)) = state.players[0].pending.active
    else {
        panic!("expected ReadyUnitsForInfluenceSelect choice with Done option");
    };
    assert_eq!(choice.options.len(), 2);

    // Choose Done (0) -> keeps all 6 Influence and leaves unit Spent.
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ResolveChoice { choice_index: 0 },
        epoch,
    )
    .unwrap();
    assert_eq!(state.players[0].influence_points, 6);
    assert_eq!(state.players[0].units[0].state, UnitState::Spent);
    assert!(state.players[0].pending.active.is_none());
}

#[test]
fn ruthless_coercion_powered_uses_preexisting_influence_and_concentration_boost() {
    // Promise (+2 Inf) before Ruthless Coercion Powered (+6 Inf -> total 8) lets player ready two Lv II units.
    let mut state = setup_playing_game(vec![CARD_PROMISE, CARD_KRANG_RUTHLESS_COERCION]);
    state.players[0].hero = Hero::Krang;
    state.players[0].flags.insert(PlayerFlags::IS_INTERACTING);
    state.source.dice.clear();
    state.players[0].pure_mana.push(ManaToken {
        color: ManaColor::Red,
        source: ManaTokenSource::Effect,
        cannot_power_spells: false,
    });
    push_spent_unit(&mut state, 0, "u_a", UNIT_UTEM_GUARDSMEN, 2);
    push_spent_unit(&mut state, 0, "u_b", UNIT_UTEM_SWORDSMEN, 2);

    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_PROMISE),
        },
        epoch,
    )
    .unwrap();
    assert_eq!(state.players[0].influence_points, 2);

    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardPowered {
            hand_index: 0,
            card_id: CardId::from(CARD_KRANG_RUTHLESS_COERCION),
            mana_color: Some(BasicManaColor::Red),
        },
        epoch,
    )
    .unwrap();
    assert_eq!(state.players[0].influence_points, 8);

    // Ready first Lv II (4 left), then second Lv II (0 left).
    for _ in 0..2 {
        let epoch = state.action_epoch;
        apply_legal_action(
            &mut state,
            &mut undo,
            0,
            &LegalAction::ResolveChoice { choice_index: 1 },
            epoch,
        )
        .unwrap();
    }
    assert_eq!(state.players[0].influence_points, 0);
    assert_eq!(state.players[0].units[0].state, UnitState::Ready);
    assert_eq!(state.players[0].units[1].state, UnitState::Ready);
    assert!(state.players[0].pending.active.is_none());

    // Concentration (+2) auto-boosts and plays Ruthless Coercion Powered from 6 to 8 Influence.
    let mut state_boost = setup_playing_game(vec![CARD_CONCENTRATION, CARD_KRANG_RUTHLESS_COERCION]);
    state_boost.players[0].hero = Hero::Krang;
    state_boost.players[0].flags.insert(PlayerFlags::IS_INTERACTING);
    state_boost.source.dice.clear();
    state_boost.players[0].pure_mana.push(ManaToken {
        color: ManaColor::Green,
        source: ManaTokenSource::Effect,
        cannot_power_spells: false,
    });
    push_spent_unit(&mut state_boost, 0, "u_a", UNIT_UTEM_GUARDSMEN, 2);
    push_spent_unit(&mut state_boost, 0, "u_b", UNIT_UTEM_SWORDSMEN, 2);

    let mut undo_b = UndoStack::new();
    let epoch = state_boost.action_epoch;
    apply_legal_action(
        &mut state_boost,
        &mut undo_b,
        0,
        &LegalAction::PlayCardPowered {
            hand_index: 0,
            card_id: CardId::from(CARD_CONCENTRATION),
            mana_color: Some(BasicManaColor::Green),
        },
        epoch,
    )
    .unwrap();
    assert!(state_boost.players[0].hand.is_empty());
    assert_eq!(state_boost.players[0].influence_points, 8);
    for _ in 0..2 {
        let epoch = state_boost.action_epoch;
        apply_legal_action(
            &mut state_boost,
            &mut undo_b,
            0,
            &LegalAction::ResolveChoice { choice_index: 1 },
            epoch,
        )
        .unwrap();
    }
    assert_eq!(state_boost.players[0].units[0].state, UnitState::Ready);
    assert_eq!(state_boost.players[0].units[1].state, UnitState::Ready);
}

#[test]
fn ruthless_coercion_powered_pruning_and_maze_and_combat_gating() {
    let play = LegalAction::PlayCardPowered {
        hand_index: 0,
        card_id: CardId::from(CARD_KRANG_RUTHLESS_COERCION),
        mana_color: Some(BasicManaColor::Red),
    };
    let undo = UndoStack::new();

    // 0 spent units outside interaction -> pruned
    let mut state0 = setup_playing_game(vec![CARD_KRANG_RUTHLESS_COERCION]);
    state0.players[0].hero = Hero::Krang;
    state0.players[0].pure_mana.push(ManaToken {
        color: ManaColor::Red,
        source: ManaTokenSource::Effect,
        cannot_power_spells: false,
    });
    assert!(!enumerate_legal_actions_with_undo(&state0, 0, &undo).actions.contains(&play));

    // Only spent Lv III unit outside interaction -> pruned
    let mut state_lv3 = state0.clone();
    push_spent_unit(&mut state_lv3, 0, "u_lv3", UNIT_NORTHERN_MONKS, 3);
    assert!(!enumerate_legal_actions_with_undo(&state_lv3, 0, &undo).actions.contains(&play));

    // Spent Lv I unit excluded by Maze restriction outside interaction -> pruned
    let mut state_maze = state0.clone();
    push_spent_unit(&mut state_maze, 0, "u_lv1", UNIT_PEASANTS, 1);
    state_maze.players[0].maze_entry = Some(mk_types::state::MazeEntryState {
        hex_coord: HexCoord::new(0, 0),
        site_type: SiteType::Maze,
        chosen_unit_instance_id: Some(UnitInstanceId::from("u_other")),
        baseline_move_points: 0,
    });
    assert!(!enumerate_legal_actions_with_undo(&state_maze, 0, &undo).actions.contains(&play));

    // When Maze allows one unit (u_lv2) and excludes another (u_lv1), only u_lv2 is offered.
    let mut state_maze_ok = state0.clone();
    state_maze_ok.source.dice.clear();
    push_spent_unit(&mut state_maze_ok, 0, "u_lv1", UNIT_PEASANTS, 1);
    push_spent_unit(&mut state_maze_ok, 0, "u_lv2", UNIT_UTEM_GUARDSMEN, 2);
    state_maze_ok.players[0].maze_entry = Some(mk_types::state::MazeEntryState {
        hex_coord: HexCoord::new(0, 0),
        site_type: SiteType::Maze,
        chosen_unit_instance_id: Some(UnitInstanceId::from("u_lv2")),
        baseline_move_points: 0,
    });
    let mut undo_maze = UndoStack::new();
    let legal_maze = enumerate_legal_actions_with_undo(&state_maze_ok, 0, &undo_maze);
    assert!(legal_maze.actions.contains(&play));
    apply_legal_action(&mut state_maze_ok, &mut undo_maze, 0, &play, legal_maze.epoch).unwrap();
    let Some(mk_types::pending::ActivePending::Choice(ref choice)) =
        state_maze_ok.players[0].pending.active
    else {
        panic!("expected ReadyUnitsForInfluenceSelect choice");
    };
    assert_eq!(choice.options.len(), 2); // Done + u_lv2 only
    assert_eq!(
        crate::choice_description::describe_choice_resolution(
            &choice.resolution,
            1,
            &state_maze_ok,
            0
        ),
        Some(format!("Ready {UNIT_UTEM_GUARDSMEN} (4 Influence)"))
    );

    // In combat without InfluenceCardsInCombat -> both Basic and Powered pruned; with InfluenceCardsInCombat -> both playable
    let play_basic = LegalAction::PlayCardBasic {
        hand_index: 0,
        card_id: CardId::from(CARD_KRANG_RUTHLESS_COERCION),
    };
    let mut state_combat = state0;
    state_combat.combat = Some(Box::new(CombatState {
        phase: CombatPhase::Block,
        ..CombatState::default()
    }));
    let combat_actions = enumerate_legal_actions_with_undo(&state_combat, 0, &undo).actions;
    assert!(!combat_actions.contains(&play_basic));
    assert!(!combat_actions.contains(&play));

    let player_id = state_combat.players[0].id.clone();
    crate::modifiers::push_modifier(
        &mut state_combat,
        0,
        "test_inf_in_combat",
        ModifierSource::Skill {
            skill_id: SkillId::from(mk_data::skills::SKILL_NOROWAS_INSPIRATION),
            player_id,
        },
        ModifierDuration::Combat,
        ModifierScope::SelfScope,
        ModifierEffect::RuleOverride {
            rule: RuleOverride::InfluenceCardsInCombat,
        },
    );
    let combat_actions_allowed =
        enumerate_legal_actions_with_undo(&state_combat, 0, &undo).actions;
    assert!(combat_actions_allowed.contains(&play_basic));
    assert!(combat_actions_allowed.contains(&play));
}

// =========================================================================
// Heroic Tale RecruitmentBonus modifier enforcement (#1749)
// =========================================================================

#[test]
fn heroic_tale_basic_and_powered_apply_recruitment_bonus() {
    // Basic: Influence 3, +1 Rep, +0 Fame per recruit
    let mut state = setup_playing_game(vec![CARD_HEROIC_TALE]);
    place_site(&mut state, SiteType::Village, false, None, None, vec![]);
    state.players[0].reputation = 0;
    state.players[0].influence_points = 1; // 1 + 3 = 4 for Peasants
    state.players[0].flags.insert(PlayerFlags::IS_INTERACTING);
    state.offers.units = vec![UnitId::from(UNIT_PEASANTS)];

    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_HEROIC_TALE),
        },
        epoch,
    )
    .unwrap();
    assert_eq!(state.players[0].influence_points, 4);

    let recruit = LegalAction::RecruitUnit {
        unit_id: UnitId::from(UNIT_PEASANTS),
        offer_index: 0,
        influence_cost: 4,
        use_bonds_of_loyalty: false,
        discount_reputation_penalty: 0,
        mana_color: None,
    };
    let epoch = state.action_epoch;
    let res = apply_legal_action(&mut state, &mut undo, 0, &recruit, epoch).unwrap();
    assert_eq!(state.players[0].reputation, 1, "Heroic Tale basic must grant +1 Rep");
    assert_eq!(state.players[0].fame, 0, "Heroic Tale basic must grant +0 Fame");
    assert!(
        res.events.iter().any(|e| matches!(
            e,
            GameEvent::ReputationChanged {
                old_value: 0,
                new_value: 1,
                ..
            }
        )),
        "expected ReputationChanged(0 -> 1) on basic Heroic Tale recruit"
    );
    assert!(
        !res.events.iter().any(|e| matches!(e, GameEvent::FameGained { .. })),
        "Heroic Tale basic must not emit FameGained"
    );

    // Powered: Influence 6, +1 Rep, +1 Fame per recruit
    let mut state = setup_playing_game(vec![CARD_HEROIC_TALE]);
    place_site(&mut state, SiteType::Village, false, None, None, vec![]);
    state.players[0].reputation = 0;
    state.players[0].influence_points = 0; // 6 >= 4 for Peasants
    state.players[0].pure_mana.push(ManaToken {
        color: ManaColor::White,
        source: ManaTokenSource::Effect,
        cannot_power_spells: false,
    });
    state.players[0].flags.insert(PlayerFlags::IS_INTERACTING);
    state.offers.units = vec![UnitId::from(UNIT_PEASANTS)];

    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardPowered {
            hand_index: 0,
            card_id: CardId::from(CARD_HEROIC_TALE),
            mana_color: Some(BasicManaColor::White),
        },
        epoch,
    )
    .unwrap();
    assert_eq!(state.players[0].influence_points, 6);

    let epoch = state.action_epoch;
    let res = apply_legal_action(&mut state, &mut undo, 0, &recruit, epoch).unwrap();
    assert_eq!(state.players[0].reputation, 1, "Heroic Tale powered must grant +1 Rep");
    assert_eq!(state.players[0].fame, 1, "Heroic Tale powered must grant +1 Fame");
    assert!(
        res.events.iter().any(|e| matches!(
            e,
            GameEvent::ReputationChanged {
                old_value: 0,
                new_value: 1,
                ..
            }
        )),
        "expected ReputationChanged(0 -> 1) on powered Heroic Tale recruit"
    );
    assert!(
        res.events.iter().any(|e| matches!(e, GameEvent::FameGained { amount: 1, .. })),
        "expected FameGained(1) on powered Heroic Tale recruit"
    );
}

fn count_recruitment_bonuses(state: &GameState) -> usize {
    state
        .active_modifiers
        .iter()
        .filter(|m| matches!(m.effect, ModifierEffect::RecruitmentBonus { .. }))
        .count()
}

fn push_recruitment_bonus(
    state: &mut GameState,
    player_idx: usize,
    reputation_per_recruit: i32,
    fame_per_recruit: u32,
) {
    let player_id = state.players[player_idx].id.clone();
    const TEST_BONUS_PREFIX: &str = "test_recruit_bonus";
    crate::modifiers::push_modifier(
        state,
        player_idx,
        TEST_BONUS_PREFIX,
        ModifierSource::Card {
            card_id: CardId::from(CARD_HEROIC_TALE),
            player_id,
        },
        ModifierDuration::Turn,
        ModifierScope::SelfScope,
        ModifierEffect::RecruitmentBonus {
            reputation_per_recruit,
            fame_per_recruit,
        },
    );
}

#[test]
fn heroic_tale_persists_across_multiple_recruits_and_expires_at_end_of_turn() {
    let mut state = setup_playing_game(vec![CARD_HEROIC_TALE]);
    place_site(&mut state, SiteType::Village, false, None, None, vec![]);
    state.players[0].level = 3; // 2 command slots
    state.players[0].reputation = 0;
    state.players[0].influence_points = 3; // 3 + 6 = 9 (Peasants 4 + Foresters 5)
    state.players[0].pure_mana.push(ManaToken {
        color: ManaColor::White,
        source: ManaTokenSource::Effect,
        cannot_power_spells: false,
    });
    state.players[0].flags.insert(PlayerFlags::IS_INTERACTING);
    state.offers.units = vec![UnitId::from(UNIT_PEASANTS), UnitId::from(UNIT_FORESTERS)];

    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardPowered {
            hand_index: 0,
            card_id: CardId::from(CARD_HEROIC_TALE),
            mana_color: Some(BasicManaColor::White),
        },
        epoch,
    )
    .unwrap();
    assert_eq!(count_recruitment_bonuses(&state), 1);

    let first = LegalAction::RecruitUnit {
        unit_id: UnitId::from(UNIT_PEASANTS),
        offer_index: 0,
        influence_cost: 4,
        use_bonds_of_loyalty: false,
        discount_reputation_penalty: 0,
        mana_color: None,
    };
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &first, epoch).unwrap();
    assert_eq!(state.players[0].reputation, 1);
    assert_eq!(state.players[0].fame, 1);
    assert_eq!(
        count_recruitment_bonuses(&state),
        1,
        "RecruitmentBonus must not be consumed on first recruit"
    );

    let second = LegalAction::RecruitUnit {
        unit_id: UnitId::from(UNIT_FORESTERS),
        offer_index: 0,
        influence_cost: 5,
        use_bonds_of_loyalty: false,
        discount_reputation_penalty: 0,
        mana_color: None,
    };
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(legal.actions.contains(&second));
    apply_legal_action(&mut state, &mut undo, 0, &second, legal.epoch).unwrap();
    assert_eq!(state.players[0].reputation, 2);
    assert_eq!(state.players[0].fame, 2);
    assert_eq!(
        count_recruitment_bonuses(&state),
        1,
        "RecruitmentBonus must stay active through turn end"
    );

    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndTurn, epoch).unwrap();
    assert_eq!(
        count_recruitment_bonuses(&state),
        0,
        "Turn-scoped RecruitmentBonus must expire at end of turn"
    );
}

#[test]
fn heroic_tale_maximal_effect_basic_stacks_additively() {
    let mut state = setup_playing_game(vec![CARD_MAXIMAL_EFFECT, CARD_HEROIC_TALE]);
    place_site(&mut state, SiteType::Village, false, None, None, vec![]);
    state.offers.advanced_actions = vec![];
    state.decks.advanced_action_deck = vec![];
    state.players[0].reputation = 0;
    state.players[0].influence_points = 0; // 3x Influence 3 = 9
    state.players[0].flags.insert(PlayerFlags::IS_INTERACTING);
    state.offers.units = vec![UnitId::from(UNIT_PEASANTS)];

    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_MAXIMAL_EFFECT),
        },
        epoch,
    )
    .unwrap();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ResolveMaximalEffect { hand_index: 0 },
        epoch,
    )
    .unwrap();
    assert_eq!(state.players[0].influence_points, 9);
    assert_eq!(count_recruitment_bonuses(&state), 3);

    let recruit = LegalAction::RecruitUnit {
        unit_id: UnitId::from(UNIT_PEASANTS),
        offer_index: 0,
        influence_cost: 4,
        use_bonds_of_loyalty: false,
        discount_reputation_penalty: 0,
        mana_color: None,
    };
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &recruit, epoch).unwrap();
    assert_eq!(
        state.players[0].reputation, 3,
        "3x Heroic Tale basic must stack additively to +3 Rep"
    );
    assert_eq!(state.players[0].fame, 0);
}

#[test]
fn heroic_tale_clamps_reputation_and_awards_fame_crossing_level_threshold() {
    let mut state = setup_playing_game(vec![CARD_HEROIC_TALE]);
    place_site(&mut state, SiteType::Village, false, None, None, vec![]);
    state.players[0].reputation = mk_data::sites::MAX_REPUTATION; // 7
    state.players[0].fame = 2; // 1 below level 2 threshold (3)
    state.players[0].level = 1;
    state.players[0].flags.insert(PlayerFlags::IS_INTERACTING);
    state.offers.units = vec![UnitId::from(UNIT_PEASANTS)];
    state.players[0]
        .flags
        .insert(PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN);
    push_recruitment_bonus(&mut state, 0, 1, 1);

    let mut undo = UndoStack::new();
    // At rep +7, Village gives +5 Influence bonus (applied once on first recruit) —
    // give 0 influence and let the rep bonus cover Peasants cost 4.
    let recruit = LegalAction::RecruitUnit {
        unit_id: UnitId::from(UNIT_PEASANTS),
        offer_index: 0,
        influence_cost: 4,
        use_bonds_of_loyalty: false,
        discount_reputation_penalty: 0,
        mana_color: None,
    };
    let epoch = state.action_epoch;
    let res = apply_legal_action(&mut state, &mut undo, 0, &recruit, epoch).unwrap();
    assert_eq!(
        state.players[0].reputation,
        mk_data::sites::MAX_REPUTATION,
        "reputation must clamp at MAX_REPUTATION"
    );
    assert_eq!(
        state.players[0].fame, 3,
        "Fame +1 must still be awarded when reputation is clamped"
    );
    assert!(
        !res.events
            .iter()
            .any(|e| matches!(e, GameEvent::ReputationChanged { .. })),
        "clamped reputation with zero delta must not emit ReputationChanged"
    );
    assert!(
        res.events
            .iter()
            .any(|e| matches!(e, GameEvent::FameGained { amount: 1, .. })),
        "expected FameGained(1) when reputation is clamped"
    );

    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndTurn, epoch).unwrap();
    assert_eq!(
        state.players[0].level, 2,
        "crossing level threshold via Heroic Tale Fame must level up at turn end"
    );
}

#[test]
fn heroic_tale_applies_to_free_recruit_without_influence_flag_and_skips_site_reward() {
    // 1. FreeRecruit (Call to Arms powered) triggers RecruitmentBonus without HAS_RECRUITED_UNIT_THIS_TURN
    let mut state = setup_playing_game(vec![CARD_CALL_TO_ARMS]);
    place_site(&mut state, SiteType::Village, false, None, None, vec![]);
    state.players[0].reputation = 0;
    state.players[0].fame = 0;
    state.players[0].flags.insert(PlayerFlags::IS_INTERACTING);
    state.players[0].pure_mana.push(ManaToken {
        color: ManaColor::White,
        source: ManaTokenSource::Effect,
        cannot_power_spells: false,
    });
    state.players[0].pure_mana.push(ManaToken {
        color: ManaColor::Black,
        source: ManaTokenSource::Effect,
        cannot_power_spells: false,
    });
    state.time_of_day = TimeOfDay::Night;
    state.offers.units = vec![UnitId::from(UNIT_PEASANTS)];
    push_recruitment_bonus(&mut state, 0, 1, 1);

    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    let res = apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardPowered {
            hand_index: 0,
            card_id: CardId::from(CARD_CALL_TO_ARMS),
            mana_color: Some(BasicManaColor::White),
        },
        epoch,
    )
    .unwrap();
    assert_eq!(state.players[0].units.len(), 1);
    assert_eq!(
        state.players[0].reputation, 1,
        "FreeRecruit must trigger RecruitmentBonus reputation"
    );
    assert_eq!(
        state.players[0].fame, 1,
        "FreeRecruit must trigger RecruitmentBonus fame"
    );
    assert!(
        !state.players[0]
            .flags
            .contains(PlayerFlags::HAS_RECRUITED_UNIT_THIS_TURN),
        "FreeRecruit must not set HAS_RECRUITED_UNIT_THIS_TURN (On Her Own invariant)"
    );
    assert!(res.events.iter().any(|e| matches!(
        e,
        GameEvent::ReputationChanged {
            old_value: 0,
            new_value: 1,
            ..
        }
    )));
    assert!(res
        .events
        .iter()
        .any(|e| matches!(e, GameEvent::FameGained { amount: 1, .. })));

    // 2. SiteReward::Unit must NOT trigger RecruitmentBonus
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    place_site(&mut state, SiteType::Village, false, None, None, vec![]);
    state.players[0].reputation = 0;
    state.players[0].fame = 0;
    state.offers.units = vec![UnitId::from(UNIT_PEASANTS)];
    push_recruitment_bonus(&mut state, 0, 1, 1);
    state.players[0].pending.active = Some(ActivePending::SiteRewardChoice {
        reward: mk_types::pending::SiteReward::Unit,
        reward_index: 0,
    });

    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::SelectReward {
            card_id: CardId::from(UNIT_PEASANTS),
            unit_id: Some(UnitId::from(UNIT_PEASANTS)),
            reward_index: 0,
        },
        epoch,
    )
    .unwrap();
    assert_eq!(state.players[0].units.len(), 1);
    assert_eq!(
        state.players[0].reputation, 0,
        "SiteReward::Unit must not trigger RecruitmentBonus reputation"
    );
    assert_eq!(
        state.players[0].fame, 0,
        "SiteReward::Unit must not trigger RecruitmentBonus fame"
    );
}

#[test]
fn heroic_tale_recruit_undo_reverts_rep_fame_and_keeps_modifier_active() {
    let mut state = setup_playing_game(vec![CARD_HEROIC_TALE]);
    place_site(&mut state, SiteType::Village, false, None, None, vec![]);
    state.players[0].reputation = 0;
    state.players[0].fame = 0;
    state.players[0].influence_points = 4;
    state.players[0].flags.insert(PlayerFlags::IS_INTERACTING);
    state.offers.units = vec![UnitId::from(UNIT_PEASANTS)];
    push_recruitment_bonus(&mut state, 0, 1, 1);

    let mut undo = UndoStack::new();
    let recruit = LegalAction::RecruitUnit {
        unit_id: UnitId::from(UNIT_PEASANTS),
        offer_index: 0,
        influence_cost: 4,
        use_bonds_of_loyalty: false,
        discount_reputation_penalty: 0,
        mana_color: None,
    };
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &recruit, epoch).unwrap();
    assert_eq!(state.players[0].reputation, 1);
    assert_eq!(state.players[0].fame, 1);
    assert_eq!(state.players[0].units.len(), 1);

    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::Undo, epoch).unwrap();
    assert_eq!(state.players[0].reputation, 0);
    assert_eq!(state.players[0].fame, 0);
    assert!(state.players[0].units.is_empty());
    assert_eq!(
        count_recruitment_bonuses(&state),
        1,
        "RecruitmentBonus installed before the recruit must remain active after Undo"
    );
}

#[test]
fn heroic_tale_self_scope_does_not_apply_to_other_player() {
    let mut state = crate::setup::create_two_player_game(42, Hero::Arythea, Hero::Tovak);
    state.phase = GamePhase::Round;
    state.round_phase = RoundPhase::PlayerTurns;
    state.current_player_index = 1;
    let coord = HexCoord { q: 77, r: 77 };
    state.map.hexes.insert(
        coord.key(),
        HexState {
            coord,
            terrain: Terrain::Plains,
            tile_id: TileId::StartingA,
            site: Some(Site {
                site_type: SiteType::Village,
                owner: None,
                is_conquered: false,
                is_burned: false,
                is_secret: false,
                city_color: None,
                mine_color: None,
                deep_mine_colors: None,
            }),
            rampaging_enemies: ArrayVec::new(),
            enemies: ArrayVec::new(),
            ruins_token: None,
            shield_tokens: Vec::new(),
        },
    );
    state.players[1].position = Some(coord);
    state.players[1].reputation = 0;
    state.players[1].fame = 0;
    state.players[1].influence_points = 4;
    state.players[1].flags.insert(PlayerFlags::IS_INTERACTING);
    state.offers.units = vec![UnitId::from(UNIT_PEASANTS)];
    push_recruitment_bonus(&mut state, 0, 1, 1);

    let mut undo = UndoStack::new();
    let recruit = LegalAction::RecruitUnit {
        unit_id: UnitId::from(UNIT_PEASANTS),
        offer_index: 0,
        influence_cost: 4,
        use_bonds_of_loyalty: false,
        discount_reputation_penalty: 0,
        mana_color: None,
    };
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 1, &recruit, epoch).unwrap();
    assert_eq!(state.players[0].reputation, 0);
    assert_eq!(state.players[0].fame, 0);
    assert_eq!(state.players[1].reputation, 0);
    assert_eq!(state.players[1].fame, 0);
}

// =========================================================================
// Noble Manners & EffectCondition::InInteraction (#1770)
// =========================================================================

#[test]
fn noble_manners_basic_and_powered_in_interaction_grant_fame_and_rep_and_undo() {
    let mut state = setup_playing_game(vec![CARD_NOROWAS_NOBLE_MANNERS]);
    place_site(&mut state, SiteType::Village, false, None, None, vec![]);
    state.players[0].reputation = 0;
    state.players[0].fame = 0;
    state.players[0].influence_points = 0;
    state.offers.units = vec![UnitId::from(UNIT_PEASANTS)];

    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::BeginInteraction, epoch).unwrap();

    // Basic during interaction: +2 Influence, +1 Fame, 0 Rep
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_NOROWAS_NOBLE_MANNERS),
        },
        epoch,
    )
    .unwrap();
    assert_eq!(state.players[0].influence_points, 2);
    assert_eq!(state.players[0].fame, 1);
    assert_eq!(state.players[0].reputation, 0);

    // Undo restores all three
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::Undo, epoch).unwrap();
    assert_eq!(state.players[0].influence_points, 0);
    assert_eq!(state.players[0].fame, 0);
    assert_eq!(state.players[0].reputation, 0);

    // Powered during interaction: +4 Influence, +1 Fame, +1 Rep
    state.players[0].pure_mana.push(ManaToken {
        color: ManaColor::White,
        source: ManaTokenSource::Effect,
        cannot_power_spells: false,
    });
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardPowered {
            hand_index: 0,
            card_id: CardId::from(CARD_NOROWAS_NOBLE_MANNERS),
            mana_color: Some(BasicManaColor::White),
        },
        epoch,
    )
    .unwrap();
    assert_eq!(state.players[0].influence_points, 4);
    assert_eq!(state.players[0].fame, 1);
    assert_eq!(state.players[0].reputation, 1);

    // Undo restores all three
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::Undo, epoch).unwrap();
    assert_eq!(state.players[0].influence_points, 0);
    assert_eq!(state.players[0].fame, 0);
    assert_eq!(state.players[0].reputation, 0);
}

const TEST_INFLUENCE_COMBAT_MOD: &str = "test_influence_in_combat";

fn push_influence_cards_in_combat(state: &mut GameState, player_idx: usize) {
    let player_id = state.players[player_idx].id.clone();
    crate::modifiers::push_modifier(
        state,
        player_idx,
        TEST_INFLUENCE_COMBAT_MOD,
        ModifierSource::Card {
            card_id: CardId::from(CARD_NOROWAS_NOBLE_MANNERS),
            player_id,
        },
        ModifierDuration::Turn,
        ModifierScope::SelfScope,
        ModifierEffect::RuleOverride {
            rule: RuleOverride::InfluenceCardsInCombat,
        },
    );
}

fn setup_combat_on_village_with_diplomacy(hand: Vec<&str>) -> GameState {
    let mut state = setup_combat_game(&[ENEMY_PROWLERS]);
    state.players[0].hand = hand.into_iter().map(CardId::from).collect();
    place_site(&mut state, SiteType::Village, false, None, None, vec![]);
    state.players[0].reputation = 0;
    state.players[0].fame = 0;
    state.players[0].influence_points = 0;
    state.players[0].pure_mana.push(ManaToken {
        color: ManaColor::White,
        source: ManaTokenSource::Effect,
        cannot_power_spells: false,
    });
    push_influence_cards_in_combat(&mut state, 0);
    state
}

#[test]
fn noble_manners_outside_interaction_on_village_grants_only_influence() {
    // 1. Direct effect-queue resolution while standing on a Village without IS_INTERACTING
    let card_def = mk_data::cards::get_card(CARD_NOROWAS_NOBLE_MANNERS)
        .expect("Noble Manners definition must exist");
    for (label, effect, expected_inf) in [
        ("basic", &card_def.basic_effect, 2),
        ("powered", &card_def.powered_effect, 4),
    ] {
        let mut state = setup_playing_game(vec![]);
        place_site(&mut state, SiteType::Village, false, None, None, vec![]);
        state.players[0].reputation = 0;
        state.players[0].fame = 0;
        state.players[0].influence_points = 0;
        assert!(!state.players[0].flags.contains(PlayerFlags::IS_INTERACTING));

        let mut queue = crate::effect_queue::EffectQueue::new();
        queue.push(effect.clone(), Some(CardId::from(CARD_NOROWAS_NOBLE_MANNERS)));
        queue.drain(&mut state, 0);

        assert_eq!(state.players[0].influence_points, expected_inf, "direct {label} influence");
        assert_eq!(state.players[0].fame, 0, "direct {label} must not grant fame outside interaction");
        assert_eq!(state.players[0].reputation, 0, "direct {label} must not grant rep outside interaction");
    }

    // 2. During IS_PEACEFUL_MOMENT_HEALING while standing on a Village without IS_INTERACTING
    for (label, powered, expected_inf) in [("basic", false, 2), ("powered", true, 4)] {
        let mut state = setup_playing_game(vec![CARD_NOROWAS_NOBLE_MANNERS]);
        place_site(&mut state, SiteType::Village, false, None, None, vec![]);
        state.players[0].reputation = 0;
        state.players[0].fame = 0;
        state.players[0].influence_points = 0;
        state.players[0].flags.insert(PlayerFlags::IS_PEACEFUL_MOMENT_HEALING);
        state.players[0].pure_mana.push(ManaToken {
            color: ManaColor::White,
            source: ManaTokenSource::Effect,
            cannot_power_spells: false,
        });
        assert!(!state.players[0].flags.contains(PlayerFlags::IS_INTERACTING));

        let mut undo = UndoStack::new();
        let epoch = state.action_epoch;
        let action = if powered {
            LegalAction::PlayCardPowered {
                hand_index: 0,
                card_id: CardId::from(CARD_NOROWAS_NOBLE_MANNERS),
                mana_color: Some(BasicManaColor::White),
            }
        } else {
            LegalAction::PlayCardBasic {
                hand_index: 0,
                card_id: CardId::from(CARD_NOROWAS_NOBLE_MANNERS),
            }
        };
        apply_legal_action(&mut state, &mut undo, 0, &action, epoch).unwrap();

        assert_eq!(state.players[0].influence_points, expected_inf, "peaceful moment {label} influence");
        assert_eq!(state.players[0].fame, 0, "peaceful moment {label} must not grant fame");
        assert_eq!(state.players[0].reputation, 0, "peaceful moment {label} must not grant rep");
    }

    // 3. In combat on a Village with InfluenceCardsInCombat (Diplomacy) and without IS_INTERACTING
    for (label, powered, expected_inf) in [("basic", false, 2), ("powered", true, 4)] {
        let mut state = setup_combat_on_village_with_diplomacy(vec![CARD_NOROWAS_NOBLE_MANNERS]);
        assert!(!state.players[0].flags.contains(PlayerFlags::IS_INTERACTING));

        let mut undo = UndoStack::new();
        let epoch = state.action_epoch;
        let action = if powered {
            LegalAction::PlayCardPowered {
                hand_index: 0,
                card_id: CardId::from(CARD_NOROWAS_NOBLE_MANNERS),
                mana_color: Some(BasicManaColor::White),
            }
        } else {
            LegalAction::PlayCardBasic {
                hand_index: 0,
                card_id: CardId::from(CARD_NOROWAS_NOBLE_MANNERS),
            }
        };
        apply_legal_action(&mut state, &mut undo, 0, &action, epoch).unwrap();

        assert_eq!(state.players[0].influence_points, expected_inf, "combat {label} influence");
        assert_eq!(state.players[0].fame, 0, "combat {label} must not grant fame");
        assert_eq!(state.players[0].reputation, 0, "combat {label} must not grant rep");
    }
}

#[test]
fn noble_manners_is_influence_only_and_suppressed_outside_interaction() {
    let card_def = mk_data::cards::get_card(CARD_NOROWAS_NOBLE_MANNERS)
        .expect("Noble Manners definition must exist");
    assert!(crate::legal_actions::cards::is_influence_only(&card_def.basic_effect));
    assert!(crate::legal_actions::cards::is_influence_only(&card_def.powered_effect));

    let mut state = setup_playing_game(vec![CARD_NOROWAS_NOBLE_MANNERS]);
    place_site(&mut state, SiteType::Village, false, None, None, vec![]);
    state.players[0].pure_mana.push(ManaToken {
        color: ManaColor::White,
        source: ManaTokenSource::Effect,
        cannot_power_spells: false,
    });
    assert!(!state.players[0].flags.contains(PlayerFlags::IS_INTERACTING));

    let undo = UndoStack::new();
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(
        !legal.actions.iter().any(|a| matches!(
            a,
            LegalAction::PlayCardBasic { card_id, .. }
                | LegalAction::PlayCardPowered { card_id, .. }
                if card_id.as_str() == CARD_NOROWAS_NOBLE_MANNERS
        )),
        "Noble Manners must stay suppressed outside interaction with no overrides, got {:?}",
        legal.actions
    );
}

#[test]
fn noble_manners_powered_with_concentration_boosts_only_influence() {
    let mut state = setup_playing_game(vec![CARD_CONCENTRATION, CARD_NOROWAS_NOBLE_MANNERS]);
    place_site(&mut state, SiteType::Village, false, None, None, vec![]);
    state.players[0].reputation = 0;
    state.players[0].fame = 0;
    state.players[0].influence_points = 0;
    state.offers.units = vec![UnitId::from(UNIT_PEASANTS)];
    state.source.dice.clear();
    state.players[0].pure_mana.push(ManaToken {
        color: ManaColor::Green,
        source: ManaTokenSource::Effect,
        cannot_power_spells: false,
    });

    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::BeginInteraction, epoch).unwrap();

    // Concentration powered (+2 card boost) auto-selects the only other action card
    // (Noble Manners) and resolves its boosted powered effect: +6 Inf, +1 Fame, +1 Rep.
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardPowered {
            hand_index: 0,
            card_id: CardId::from(CARD_CONCENTRATION),
            mana_color: Some(BasicManaColor::Green),
        },
        epoch,
    )
    .unwrap();

    assert!(state.players[0].hand.is_empty());
    assert_eq!(state.players[0].influence_points, 6);
    assert_eq!(state.players[0].fame, 1);
    assert_eq!(state.players[0].reputation, 1);
}

#[test]
fn noble_manners_powered_at_reputation_cap_still_grants_influence_and_fame() {
    let mut state = setup_playing_game(vec![CARD_NOROWAS_NOBLE_MANNERS]);
    place_site(&mut state, SiteType::Village, false, None, None, vec![]);
    state.players[0].reputation = MAX_REPUTATION;
    state.players[0].fame = 0;
    state.players[0].influence_points = 0;
    state.offers.units = vec![UnitId::from(UNIT_PEASANTS)];
    state.players[0].pure_mana.push(ManaToken {
        color: ManaColor::White,
        source: ManaTokenSource::Effect,
        cannot_power_spells: false,
    });

    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::BeginInteraction, epoch).unwrap();

    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardPowered {
            hand_index: 0,
            card_id: CardId::from(CARD_NOROWAS_NOBLE_MANNERS),
            mana_color: Some(BasicManaColor::White),
        },
        epoch,
    )
    .unwrap();

    assert_eq!(state.players[0].influence_points, 4);
    assert_eq!(state.players[0].fame, 1);
    assert_eq!(state.players[0].reputation, MAX_REPUTATION);
}

#[test]
fn charm_basic_respects_is_interacting_flag_in_combat_village_and_volkares_camp() {
    // 1. Standing on a Village in combat with InfluenceCardsInCombat (not interacting):
    //    Charm basic gives +4 Influence and NO crystal/discount pending choice.
    let mut combat_state = setup_combat_on_village_with_diplomacy(vec![CARD_CHARM]);
    assert!(!combat_state.players[0].flags.contains(PlayerFlags::IS_INTERACTING));
    let mut undo = UndoStack::new();
    let epoch = combat_state.action_epoch;
    apply_legal_action(
        &mut combat_state,
        &mut undo,
        0,
        &LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_CHARM),
        },
        epoch,
    )
    .unwrap();
    assert_eq!(combat_state.players[0].influence_points, 4);
    assert!(
        combat_state.players[0].pending.active.is_none(),
        "Charm basic outside interaction must not present crystal/discount choice, got {:?}",
        combat_state.players[0].pending.active
    );

    // 2. After BeginInteraction at a Village: Charm basic presents the 5-option choice.
    let mut village_state = setup_playing_game(vec![CARD_CHARM]);
    place_site(&mut village_state, SiteType::Village, false, None, None, vec![]);
    village_state.players[0].influence_points = 0;
    village_state.players[0].pure_mana.push(ManaToken {
        color: ManaColor::White,
        source: ManaTokenSource::Effect,
        cannot_power_spells: false,
    });
    village_state.offers.units = vec![UnitId::from(UNIT_PEASANTS)];
    let mut undo = UndoStack::new();
    let epoch = village_state.action_epoch;
    apply_legal_action(
        &mut village_state,
        &mut undo,
        0,
        &LegalAction::BeginInteraction,
        epoch,
    )
    .unwrap();
    let epoch = village_state.action_epoch;
    apply_legal_action(
        &mut village_state,
        &mut undo,
        0,
        &LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_CHARM),
        },
        epoch,
    )
    .unwrap();
    assert_eq!(village_state.players[0].influence_points, 4);
    match &village_state.players[0].pending.active {
        Some(ActivePending::Choice(choice)) => assert_eq!(choice.options.len(), 5),
        other => panic!("Expected 5-option Choice at Village interaction, got {other:?}"),
    }

    // 3. After BeginInteraction on an empty hex adjacent to conquered Volkare's Camp:
    //    player_site_type is None, yet IS_INTERACTING is set, so Charm basic still presents 5 options.
    let mut camp_state = setup_playing_game(vec![CARD_CHARM]);
    let camp_coord = HexCoord { q: 50, r: 50 };
    let adj_coord = HexCoord { q: 51, r: 50 };
    camp_state.map.hexes.insert(
        camp_coord.key(),
        HexState {
            coord: camp_coord,
            terrain: Terrain::Plains,
            tile_id: TileId::StartingA,
            site: Some(Site {
                site_type: SiteType::VolkaresCamp,
                owner: None,
                is_conquered: true,
                is_burned: false,
                is_secret: false,
                city_color: None,
                mine_color: None,
                deep_mine_colors: None,
            }),
            rampaging_enemies: ArrayVec::new(),
            enemies: ArrayVec::new(),
            ruins_token: None,
            shield_tokens: Vec::new(),
        },
    );
    camp_state.map.hexes.insert(
        adj_coord.key(),
        HexState {
            coord: adj_coord,
            terrain: Terrain::Plains,
            tile_id: TileId::StartingA,
            site: None,
            rampaging_enemies: ArrayVec::new(),
            enemies: ArrayVec::new(),
            ruins_token: None,
            shield_tokens: Vec::new(),
        },
    );
    camp_state.volkare_camp = Some(mk_types::state::VolkareCampState {
        coord: camp_coord,
        level: 5,
        is_conquered: true,
        pursued_hexes: std::collections::BTreeMap::new(),
    });
    camp_state.players[0].position = Some(adj_coord);
    camp_state.players[0].influence_points = 0;
    camp_state.players[0].pure_mana.push(ManaToken {
        color: ManaColor::White,
        source: ManaTokenSource::Effect,
        cannot_power_spells: false,
    });
    assert!(crate::movement::player_site_type(&camp_state, 0).is_none());

    let mut undo = UndoStack::new();
    let epoch = camp_state.action_epoch;
    apply_legal_action(
        &mut camp_state,
        &mut undo,
        0,
        &LegalAction::BeginInteraction,
        epoch,
    )
    .unwrap();
    let epoch = camp_state.action_epoch;
    apply_legal_action(
        &mut camp_state,
        &mut undo,
        0,
        &LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_CHARM),
        },
        epoch,
    )
    .unwrap();
    assert_eq!(camp_state.players[0].influence_points, 4);
    match &camp_state.players[0].pending.active {
        Some(ActivePending::Choice(choice)) => assert_eq!(choice.options.len(), 5),
        other => panic!("Expected 5-option Choice at Volkare's Camp interaction, got {other:?}"),
    }
}

#[test]
fn learning_basic_playable_in_wilderness_at_x_space() {
    use mk_data::cards::{CARD_LEARNING, CARD_MARCH, CARD_PROMISE, CARD_RAGE};
    use mk_types::modifier::LearningDestination;

    let mut state = setup_playing_game(vec![CARD_LEARNING, CARD_PROMISE, CARD_MARCH, CARD_RAGE]);
    let coord = HexCoord { q: 77, r: 77 };
    state.map.hexes.insert(
        coord.key(),
        HexState {
            coord,
            terrain: Terrain::Plains,
            tile_id: TileId::StartingA,
            site: None,
            rampaging_enemies: ArrayVec::new(),
            enemies: ArrayVec::new(),
            ruins_token: None,
            shield_tokens: Vec::new(),
        },
    );
    state.offers.advanced_actions = vec![CardId::from(CARD_AGILITY), CardId::from(CARD_HEROIC_TALE)];
    state.decks.advanced_action_deck = vec![CardId::from(CARD_MAXIMAL_EFFECT)];
    let player = &mut state.players[0];
    player.position = Some(coord);
    player.reputation = mk_data::sites::X_SPACE_REPUTATION;
    player.flags.remove(PlayerFlags::IS_INTERACTING);

    // Before Learning is played: Promise (pure Influence) and sideways Influence are suppressed.
    let before = crate::legal_actions::enumerate_legal_actions(&state, 0);
    assert!(
        before.actions.iter().any(|a| matches!(
            a,
            LegalAction::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_LEARNING
        )),
        "Learning basic must be playable outside site interaction even at X-space reputation"
    );
    assert!(
        !before.actions.iter().any(|a| matches!(
            a,
            LegalAction::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_PROMISE
        )),
        "Pure-Influence Promise must remain suppressed before Learning is active"
    );
    assert!(
        !before.actions.iter().any(|a| matches!(
            a,
            LegalAction::PlayCardSideways {
                sideways_as: SidewaysAs::Influence,
                ..
            }
        )),
        "Sideways Influence must remain suppressed before Learning is active"
    );

    // Play Learning basic (+2 Inf, LearningDiscount(6, Discard)).
    let mut undo = UndoStack::new();
    let learning_idx = state.players[0]
        .hand
        .iter()
        .position(|c| c.as_str() == CARD_LEARNING)
        .unwrap();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardBasic {
            hand_index: learning_idx,
            card_id: CardId::from(CARD_LEARNING),
        },
        epoch,
    )
    .expect("Play Learning basic");
    assert_eq!(state.players[0].influence_points, 2);

    // With LearningDiscount active on Plains: pure-Influence Promise and both sideways Move+Influence appear.
    let mid = crate::legal_actions::enumerate_legal_actions(&state, 0);
    assert!(
        mid.actions.iter().any(|a| matches!(
            a,
            LegalAction::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_PROMISE
        )),
        "Pure-Influence Promise must unlock while LearningDiscount is active"
    );
    assert!(
        mid.actions.iter().any(|a| matches!(
            a,
            LegalAction::PlayCardSideways {
                sideways_as: SidewaysAs::Move,
                ..
            }
        )),
        "Sideways Move must coexist with sideways Influence while LearningDiscount is active"
    );
    assert!(
        mid.actions.iter().any(|a| matches!(
            a,
            LegalAction::PlayCardSideways {
                sideways_as: SidewaysAs::Influence,
                ..
            }
        )),
        "Sideways Influence must unlock while LearningDiscount is active"
    );

    // Play Promise basic (+2 Inf) and two cards sideways as Influence (+2 Inf) -> reach 6 Influence.
    for (card_id, is_sideways) in [(CARD_PROMISE, false), (CARD_MARCH, true), (CARD_RAGE, true)] {
        let idx = state.players[0]
            .hand
            .iter()
            .position(|c| c.as_str() == card_id)
            .unwrap();
        let action = if is_sideways {
            LegalAction::PlayCardSideways {
                hand_index: idx,
                card_id: CardId::from(card_id),
                sideways_as: SidewaysAs::Influence,
            }
        } else {
            LegalAction::PlayCardBasic {
                hand_index: idx,
                card_id: CardId::from(card_id),
            }
        };
        let epoch = state.action_epoch;
        apply_legal_action(&mut state, &mut undo, 0, &action, epoch).unwrap();
    }
    assert_eq!(state.players[0].influence_points, 6);

    let ready = crate::legal_actions::enumerate_legal_actions(&state, 0);
    let buy_action = LegalAction::BuyLearningAdvancedAction {
        card_id: CardId::from(CARD_AGILITY),
        offer_index: 0,
        destination: LearningDestination::Discard,
    };
    assert!(
        ready.actions.contains(&buy_action),
        "BuyLearningAdvancedAction (Discard) must be enumerated at 6 raw Influence even at X-space"
    );

    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &buy_action, epoch)
        .expect("BuyLearningAdvancedAction must succeed");

    let p = &state.players[0];
    assert_eq!(p.influence_points, 0);
    assert!(p.discard.contains(&CardId::from(CARD_AGILITY)));
    assert!(!p.hand.contains(&CardId::from(CARD_AGILITY)));
    assert_eq!(
        state.offers.advanced_actions,
        vec![CardId::from(CARD_MAXIMAL_EFFECT), CardId::from(CARD_HEROIC_TALE)],
        "Offer slot 0 must replenish from top of AA deck"
    );
    assert!(state.decks.advanced_action_deck.is_empty());
    assert!(!crate::commerce::has_active_learning_discount(&state, 0));
    assert!(!p.flags.contains(PlayerFlags::HAS_TAKEN_ACTION_THIS_TURN));
    assert!(!p.flags.contains(PlayerFlags::MOVEMENT_ENDED_THIS_TURN));
    assert!(
        !undo.can_undo(),
        "BuyLearningAdvancedAction must set an Undo checkpoint"
    );

    // After modifier is consumed, pure-Influence cards and sideways Influence disappear again.
    state.players[0].hand.push(CardId::from(CARD_PROMISE));
    let after = crate::legal_actions::enumerate_legal_actions(&state, 0);
    assert!(!after.actions.iter().any(|a| matches!(
        a,
        LegalAction::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_PROMISE
    )));
    assert!(!after.actions.iter().any(|a| matches!(
        a,
        LegalAction::PlayCardSideways {
            sideways_as: SidewaysAs::Influence,
            ..
        }
    )));
}

#[test]
fn learning_powered_places_aa_in_hand_and_is_playable_same_turn() {
    use mk_data::cards::CARD_LEARNING;
    use mk_types::modifier::LearningDestination;

    let mut state = setup_playing_game(vec![CARD_LEARNING]);
    let coord = HexCoord { q: 77, r: 77 };
    state.map.hexes.insert(
        coord.key(),
        HexState {
            coord,
            terrain: Terrain::Plains,
            tile_id: TileId::StartingA,
            site: None,
            rampaging_enemies: ArrayVec::new(),
            enemies: ArrayVec::new(),
            ruins_token: None,
            shield_tokens: Vec::new(),
        },
    );
    state.offers.advanced_actions = vec![CardId::from(CARD_AGILITY)];
    state.players[0].position = Some(coord);
    state.players[0].pure_mana.push(ManaToken {
        color: ManaColor::White,
        source: ManaTokenSource::Effect,
        cannot_power_spells: false,
    });

    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardPowered {
            hand_index: 0,
            card_id: CardId::from(CARD_LEARNING),
            mana_color: Some(BasicManaColor::White),
        },
        epoch,
    )
    .expect("Play Learning powered with white mana");
    assert_eq!(state.players[0].influence_points, 4);

    // Top up to 9 Influence and buy Agility to hand.
    state.players[0].influence_points = 9;
    let buy = LegalAction::BuyLearningAdvancedAction {
        card_id: CardId::from(CARD_AGILITY),
        offer_index: 0,
        destination: LearningDestination::Hand,
    };
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &buy, epoch).unwrap();

    assert_eq!(state.players[0].influence_points, 0);
    assert!(state.players[0].hand.contains(&CardId::from(CARD_AGILITY)));
    assert!(!state.players[0].discard.contains(&CardId::from(CARD_AGILITY)));

    let post = crate::legal_actions::enumerate_legal_actions(&state, 0);
    assert!(
        post.actions.iter().any(|a| matches!(
            a,
            LegalAction::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_AGILITY
        )),
        "AA gained to hand via powered Learning must be immediately playable on the same turn"
    );
}

fn push_learning_discount(
    state: &mut GameState,
    cost: u32,
    destination: mk_types::modifier::LearningDestination,
) {
    let player_id = state.players[0].id.clone();
    crate::modifiers::push_modifier(
        state,
        0,
        "test_learning",
        ModifierSource::Card {
            card_id: CardId::from(mk_data::cards::CARD_LEARNING),
            player_id,
        },
        ModifierDuration::Turn,
        ModifierScope::SelfScope,
        ModifierEffect::LearningDiscount { cost, destination },
    );
}

#[test]
fn learning_once_per_turn_and_maximal_effect_deduplication() {
    use mk_types::modifier::LearningDestination;

    let mut state = setup_playing_game(vec![]);
    let coord = HexCoord { q: 77, r: 77 };
    state.map.hexes.insert(
        coord.key(),
        HexState {
            coord,
            terrain: Terrain::Plains,
            tile_id: TileId::StartingA,
            site: None,
            rampaging_enemies: ArrayVec::new(),
            enemies: ArrayVec::new(),
            ruins_token: None,
            shield_tokens: Vec::new(),
        },
    );
    state.players[0].position = Some(coord);
    state.players[0].influence_points = 18;
    state.offers.advanced_actions = vec![CardId::from(CARD_AGILITY), CardId::from(CARD_HEROIC_TALE)];

    // Single LearningDiscount(6, Discard) allows exactly one purchase even with 18 Influence.
    push_learning_discount(&mut state, 6, LearningDestination::Discard);
    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::BuyLearningAdvancedAction {
            card_id: CardId::from(CARD_AGILITY),
            offer_index: 0,
            destination: LearningDestination::Discard,
        },
        epoch,
    )
    .unwrap();
    let after_one = crate::legal_actions::enumerate_legal_actions(&state, 0);
    assert!(
        !after_one
            .actions
            .iter()
            .any(|a| matches!(a, LegalAction::BuyLearningAdvancedAction { .. })),
        "Single LearningDiscount must be consumed after one purchase"
    );

    // Maximal Effect basic on Learning: 3× LearningDiscount(6, Discard) deduplicates enumeration
    // and consumes exactly 1 modifier per purchase.
    state.players[0].influence_points = 18;
    state.offers.advanced_actions = vec![
        CardId::from(CARD_AGILITY),
        CardId::from(CARD_HEROIC_TALE),
        CardId::from(CARD_CALL_TO_ARMS),
    ];
    for _ in 0..3 {
        push_learning_discount(&mut state, 6, LearningDestination::Discard);
    }
    let enumerated = crate::legal_actions::enumerate_legal_actions(&state, 0);
    let learning_buys: Vec<_> = enumerated
        .actions
        .iter()
        .filter(|a| matches!(a, LegalAction::BuyLearningAdvancedAction { .. }))
        .collect();
    assert_eq!(
        learning_buys.len(),
        3,
        "3 identical LearningDiscount modifiers must deduplicate to 1 action per offer slot"
    );

    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::BuyLearningAdvancedAction {
            card_id: CardId::from(CARD_AGILITY),
            offer_index: 0,
            destination: LearningDestination::Discard,
        },
        epoch,
    )
    .unwrap();
    let remaining = state
        .active_modifiers
        .iter()
        .filter(|m| matches!(m.effect, ModifierEffect::LearningDiscount { .. }))
        .count();
    assert_eq!(remaining, 2, "Purchase must consume exactly 1 matching modifier");
}

#[test]
fn learning_coexists_with_hand_discard_and_green_city_without_reputation_bonus() {
    use mk_types::modifier::LearningDestination;

    // Part A: Reputation +5 at a Village does NOT subsidize Learning or set REPUTATION_BONUS_APPLIED_THIS_TURN.
    let mut rep_state = setup_playing_game(vec![]);
    let village_coord = place_site(&mut rep_state, SiteType::Village, false, None, None, vec![]);
    rep_state.players[0].position = Some(village_coord);
    rep_state.players[0].reputation = 5; // +2 bonus
    rep_state.players[0].influence_points = 4; // 4 + 2 would be 6 if reputation applied
    rep_state.offers.advanced_actions = vec![CardId::from(CARD_AGILITY)];
    push_learning_discount(&mut rep_state, 6, LearningDestination::Discard);
    let low_inf = crate::legal_actions::enumerate_legal_actions(&rep_state, 0);
    assert!(
        !low_inf
            .actions
            .iter()
            .any(|a| matches!(a, LegalAction::BuyLearningAdvancedAction { .. })),
        "Reputation +5 bonus must NOT subsidize Learning at raw influence 4"
    );

    rep_state.players[0].influence_points = 6;
    rep_state.players[0].flags.insert(PlayerFlags::IS_INTERACTING);
    let mut undo = UndoStack::new();
    let epoch = rep_state.action_epoch;
    apply_legal_action(
        &mut rep_state,
        &mut undo,
        0,
        &LegalAction::BuyLearningAdvancedAction {
            card_id: CardId::from(CARD_AGILITY),
            offer_index: 0,
            destination: LearningDestination::Discard,
        },
        epoch,
    )
    .unwrap();
    assert!(
        !rep_state.players[0]
            .flags
            .contains(PlayerFlags::REPUTATION_BONUS_APPLIED_THIS_TURN),
        "Learning must NOT apply or mark REPUTATION_BONUS_APPLIED_THIS_TURN"
    );

    // Part B: Simultaneous Green City + Basic Learning (Discard) + Powered Learning (Hand).
    let mut state = setup_playing_game(vec![]);
    let city_coord = place_site(
        &mut state,
        SiteType::City,
        true,
        None,
        Some(BasicManaColor::Green),
        vec![],
    );
    state.players[0].position = Some(city_coord);
    state.players[0].flags.insert(PlayerFlags::IS_INTERACTING);
    state.players[0].influence_points = 12;
    state.offers.advanced_actions = vec![CardId::from(CARD_AGILITY)];
    for (cost, dest) in [
        (6, LearningDestination::Discard),
        (9, LearningDestination::Hand),
    ] {
        push_learning_discount(&mut state, cost, dest);
    }

    let actions = crate::legal_actions::enumerate_legal_actions(&state, 0);
    assert!(actions.actions.contains(&LegalAction::BuyCityAdvancedAction {
        card_id: CardId::from(CARD_AGILITY),
        offer_index: 0,
    }));
    assert!(actions.actions.contains(&LegalAction::BuyLearningAdvancedAction {
        card_id: CardId::from(CARD_AGILITY),
        offer_index: 0,
        destination: LearningDestination::Discard,
    }));
    assert!(actions.actions.contains(&LegalAction::BuyLearningAdvancedAction {
        card_id: CardId::from(CARD_AGILITY),
        offer_index: 0,
        destination: LearningDestination::Hand,
    }));

    // Execute Hand purchase — must consume only the Hand modifier and leave Discard modifier intact.
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::BuyLearningAdvancedAction {
            card_id: CardId::from(CARD_AGILITY),
            offer_index: 0,
            destination: LearningDestination::Hand,
        },
        epoch,
    )
    .unwrap();
    assert!(state.players[0].hand.contains(&CardId::from(CARD_AGILITY)));
    assert!(!state.players[0].flags.contains(PlayerFlags::HAS_TAKEN_ACTION_THIS_TURN));
    let remaining_dests: Vec<_> = state
        .active_modifiers
        .iter()
        .filter_map(|m| match m.effect {
            ModifierEffect::LearningDiscount { destination, .. } => Some(destination),
            _ => None,
        })
        .collect();
    assert_eq!(remaining_dests, vec![LearningDestination::Discard]);
}

#[test]
fn learning_blocked_on_empty_offer_resting_and_combat() {
    use mk_data::cards::CARD_LEARNING;
    use mk_types::modifier::LearningDestination;

    let mut state = setup_playing_game(vec![CARD_LEARNING]);
    let coord = HexCoord { q: 77, r: 77 };
    state.map.hexes.insert(
        coord.key(),
        HexState {
            coord,
            terrain: Terrain::Plains,
            tile_id: TileId::StartingA,
            site: None,
            rampaging_enemies: ArrayVec::new(),
            enemies: ArrayVec::new(),
            ruins_token: None,
            shield_tokens: Vec::new(),
        },
    );
    state.players[0].position = Some(coord);
    state.players[0].influence_points = 10;
    push_learning_discount(&mut state, 6, LearningDestination::Discard);

    // Empty AA offer.
    state.offers.advanced_actions.clear();
    let empty = crate::legal_actions::enumerate_legal_actions(&state, 0);
    assert!(!empty
        .actions
        .iter()
        .any(|a| matches!(a, LegalAction::BuyLearningAdvancedAction { .. })));

    // Restore offer, test resting / has-rested.
    state.offers.advanced_actions = vec![CardId::from(CARD_AGILITY)];
    state.players[0].flags.insert(PlayerFlags::IS_RESTING);
    let resting = crate::legal_actions::enumerate_legal_actions(&state, 0);
    assert!(!resting
        .actions
        .iter()
        .any(|a| matches!(a, LegalAction::BuyLearningAdvancedAction { .. })));
    state.players[0].flags.remove(PlayerFlags::IS_RESTING);
    state.players[0]
        .flags
        .insert(PlayerFlags::HAS_RESTED_THIS_TURN);
    let has_rested = crate::legal_actions::enumerate_legal_actions(&state, 0);
    assert!(!has_rested
        .actions
        .iter()
        .any(|a| matches!(a, LegalAction::BuyLearningAdvancedAction { .. })));
    state.players[0]
        .flags
        .remove(PlayerFlags::HAS_RESTED_THIS_TURN);

    // Combat guard: neither Learning card nor BuyLearningAdvancedAction legal in Attack/RangedSiege.
    let mut combat_state = setup_combat_game(&[ENEMY_PROWLERS]);
    combat_state.players[0].hand = vec![CardId::from(CARD_LEARNING)];
    combat_state.combat.as_mut().unwrap().phase = CombatPhase::Block;
    combat_state.players[0].influence_points = 10;
    combat_state.offers.advanced_actions = vec![CardId::from(CARD_AGILITY)];
    push_learning_discount(&mut combat_state, 6, LearningDestination::Discard);
    let in_combat = crate::legal_actions::enumerate_legal_actions(&combat_state, 0);
    assert!(!in_combat
        .actions
        .iter()
        .any(|a| matches!(a, LegalAction::BuyLearningAdvancedAction { .. })));
    assert!(
        !in_combat.actions.iter().any(|a| matches!(
            a,
            LegalAction::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_LEARNING
        )),
        "Learning must be dominated in combat without InfluenceCardsInCombat"
    );
}

#[test]
fn learning_unlocks_influence_choices_discard_for_bonus_and_skills_outside_interaction() {
    use mk_data::cards::{CARD_IMPROVISATION, CARD_MARCH};
    use mk_data::skills::SKILL_ARYTHEA_DARK_NEGOTIATION;
    use mk_types::effect::CardEffect;
    use mk_types::modifier::LearningDestination;
    use mk_types::pending::{ChoiceResolution, PendingChoice, PendingDiscardForBonus};

    let mut state = setup_playing_game(vec![CARD_MARCH]);
    let coord = HexCoord { q: 77, r: 77 };
    state.map.hexes.insert(
        coord.key(),
        HexState {
            coord,
            terrain: Terrain::Plains,
            tile_id: TileId::StartingA,
            site: None,
            rampaging_enemies: ArrayVec::new(),
            enemies: ArrayVec::new(),
            ruins_token: None,
            shield_tokens: Vec::new(),
        },
    );
    state.players[0].position = Some(coord);
    state.players[0].flags.remove(PlayerFlags::IS_INTERACTING);
    state.players[0]
        .skills
        .push(mk_types::ids::SkillId::from(SKILL_ARYTHEA_DARK_NEGOTIATION));

    // Before Learning: Dark Negotiation is suppressed outside interaction.
    let before = crate::legal_actions::enumerate_legal_actions(&state, 0);
    assert!(!before.actions.iter().any(|a| matches!(
        a,
        LegalAction::UseSkill { skill_id } if skill_id.as_str() == SKILL_ARYTHEA_DARK_NEGOTIATION
    )));

    // Activate LearningDiscount(6, Discard).
    push_learning_discount(&mut state, 6, LearningDestination::Discard);

    // 1. Influence-only skill unlocked.
    let with_skill = crate::legal_actions::enumerate_legal_actions(&state, 0);
    assert!(with_skill.actions.iter().any(|a| matches!(
        a,
        LegalAction::UseSkill { skill_id } if skill_id.as_str() == SKILL_ARYTHEA_DARK_NEGOTIATION
    )));

    // 2. Pending Choice GainInfluence option unlocked.
    state.players[0].pending.active = Some(ActivePending::Choice(PendingChoice {
        card_id: Some(CardId::from(CARD_MARCH)),
        skill_id: None,
        unit_instance_id: None,
        options: vec![
            CardEffect::GainMove { amount: 2 },
            CardEffect::GainInfluence { amount: 2 },
        ],
        continuation: Vec::new(),
        resolution: ChoiceResolution::Standard,
        movement_bonus_applied: false,
    }));
    let with_choice = crate::legal_actions::enumerate_legal_actions(&state, 0);
    assert!(with_choice
        .actions
        .contains(&LegalAction::ResolveChoice { choice_index: 1 }));

    // 3. DiscardForBonus (Improvisation) GainInfluence option unlocked.
    state.players[0].pending.active = Some(ActivePending::DiscardForBonus(PendingDiscardForBonus {
        source_card_id: CardId::from(CARD_IMPROVISATION),
        choice_options: vec![
            CardEffect::GainMove { amount: 3 },
            CardEffect::GainInfluence { amount: 3 },
        ],
        bonus_per_card: 2,
        max_discards: 1,
        discard_filter: DiscardForBonusFilter::AnyMaxOneWound,
    }));
    let with_dfb = crate::legal_actions::enumerate_legal_actions(&state, 0);
    assert!(with_dfb.actions.iter().any(|a| matches!(
        a,
        LegalAction::ResolveDiscardForBonus {
            choice_index: 1,
            ..
        }
    )));
}
