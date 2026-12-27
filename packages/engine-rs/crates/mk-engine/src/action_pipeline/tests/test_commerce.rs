//! Tests for shared commerce eligibility, cost calculations, action ordering,
//! and pre-mutation transaction validation (#1255).

use super::*;
use arrayvec::ArrayVec;
use mk_data::cards::{
    CARD_AGILITY, CARD_BLOOD_RAGE, CARD_CRYSTAL_MASTERY, CARD_FIREBALL, CARD_ICE_BOLT, CARD_MARCH,
    CARD_POWER_OF_CRYSTALS, CARD_RESTORATION, CARD_RUBY_RING, CARD_SNOWSTORM, CARD_WOUND,
};
use mk_data::units::{
    UNIT_ALTEM_MAGES, UNIT_FORESTERS, UNIT_HERBALIST, UNIT_HERO_BLUE, UNIT_NORTHERN_MONKS,
    UNIT_PEASANTS, UNIT_SCOUTS, UNIT_THUGS, UNIT_UTEM_GUARDSMEN, UNIT_UTEM_SWORDSMEN,
};
use mk_types::hex::HexCoord;
use mk_types::ids::{PlayerId, UnitId, UnitInstanceId};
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
        },
        LegalAction::RecruitUnit {
            unit_id: UnitId::from(UNIT_THUGS),
            offer_index: 2,
            influence_cost: 7,
            use_bonds_of_loyalty: false,
        },
        LegalAction::RecruitUnit {
            unit_id: UnitId::from(UNIT_HERBALIST),
            offer_index: 3,
            influence_cost: 3,
            use_bonds_of_loyalty: false,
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
                },
                LegalAction::RecruitUnit {
                    unit_id: UnitId::from(UNIT_SCOUTS),
                    offer_index: 1,
                    influence_cost: 4,
                    use_bonds_of_loyalty: false,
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
