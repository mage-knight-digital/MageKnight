//! Tests for shared commerce eligibility, cost calculations, action ordering,
//! and pre-mutation transaction validation (#1255).

use super::*;
use arrayvec::ArrayVec;
use mk_data::cards::{
    CARD_AGILITY, CARD_BLOOD_RAGE, CARD_CALL_TO_ARMS, CARD_CHARM, CARD_CRYSTAL_MASTERY,
    CARD_FIREBALL, CARD_ICE_BOLT, CARD_MARCH, CARD_POWER_OF_CRYSTALS, CARD_RESTORATION,
    CARD_RUBY_RING, CARD_SNOWSTORM, CARD_WOUND,
};
use mk_data::skills::SKILL_NOROWAS_BONDS_OF_LOYALTY;
use mk_data::units::{
    UNIT_ALTEM_MAGES, UNIT_FORESTERS, UNIT_GUARDIAN_GOLEMS, UNIT_HERBALIST, UNIT_HERO_BLUE,
    UNIT_NORTHERN_MONKS, UNIT_PEASANTS, UNIT_SCOUTS, UNIT_THUGS, UNIT_UTEM_GUARDSMEN,
    UNIT_UTEM_SWORDSMEN,
};
use mk_types::hex::HexCoord;
use mk_types::ids::{PlayerId, UnitId, UnitInstanceId};
use mk_types::modifier::{ModifierDuration, ModifierEffect, ModifierScope, ModifierSource};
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
    };
    let hero_action = LegalAction::RecruitUnit {
        unit_id: UnitId::from(UNIT_HERO_BLUE),
        offer_index: 1,
        influence_cost: 5,
        use_bonds_of_loyalty: false,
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
    };
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &first, epoch).unwrap();
    assert_eq!(count_recruit_discounts(&state), 2);

    let second = LegalAction::RecruitUnit {
        unit_id: UnitId::from(UNIT_FORESTERS),
        offer_index: 0,
        influence_cost: 3, // 5 - 2
        use_bonds_of_loyalty: false,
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
