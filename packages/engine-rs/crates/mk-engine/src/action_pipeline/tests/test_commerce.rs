//! Tests for shared commerce eligibility, cost calculations, action ordering,
//! and pre-mutation transaction validation (#1255).

use super::*;
use arrayvec::ArrayVec;
use mk_types::hex::HexCoord;
use mk_types::ids::{PlayerId, UnitId, UnitInstanceId};
use mk_types::state::{ManaToken, ManaTokenSource};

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

fn make_unit(instance_id: &str, unit_id: &str, level: u8, wounded: bool) -> PlayerUnit {
    PlayerUnit {
        instance_id: UnitInstanceId::from(instance_id),
        unit_id: UnitId::from(unit_id),
        level,
        state: UnitState::Ready,
        wounded,
        poisoned: false,
        used_resistance_this_combat: false,
        used_ability_indices: Vec::new(),
        mana_token: None,
    }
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
    let state_before = state.clone();
    let undo_depth_before = undo.depth();
    let checkpoint_before = undo.is_checkpoint_active();
    let epoch = state.action_epoch;

    let result = apply_legal_action(state, undo, 0, action, epoch);
    assert!(result.is_err(), "{context}: expected Err, got {result:?}");

    assert_eq!(
        state.players[0].influence_points, state_before.players[0].influence_points,
        "{context}: influence_points mutated on rejection"
    );
    assert_eq!(
        state.players[0].flags, state_before.players[0].flags,
        "{context}: player flags mutated on rejection"
    );
    assert_eq!(
        state.players[0].deck, state_before.players[0].deck,
        "{context}: player deck mutated on rejection"
    );
    assert_eq!(
        state.players[0].hand, state_before.players[0].hand,
        "{context}: player hand mutated on rejection"
    );
    assert_eq!(
        state.players[0].units.len(),
        state_before.players[0].units.len(),
        "{context}: player units mutated on rejection"
    );
    assert_eq!(
        state.players[0].pure_mana.len(),
        state_before.players[0].pure_mana.len(),
        "{context}: player pure_mana mutated on rejection"
    );
    assert_eq!(
        state.players[0].crystals, state_before.players[0].crystals,
        "{context}: player crystals mutated on rejection"
    );
    assert_eq!(
        state.players[0].pending.active.is_none(),
        state_before.players[0].pending.active.is_none(),
        "{context}: player pending mutated on rejection"
    );
    assert_eq!(
        state.offers.spells, state_before.offers.spells,
        "{context}: spell offer mutated on rejection"
    );
    assert_eq!(
        state.offers.advanced_actions, state_before.offers.advanced_actions,
        "{context}: AA offer mutated on rejection"
    );
    assert_eq!(
        state.offers.monastery_advanced_actions,
        state_before.offers.monastery_advanced_actions,
        "{context}: monastery AA offer mutated on rejection"
    );
    assert_eq!(
        state.offers.units, state_before.offers.units,
        "{context}: unit offer mutated on rejection"
    );
    assert_eq!(
        state.decks.spell_deck, state_before.decks.spell_deck,
        "{context}: spell deck mutated on rejection"
    );
    assert_eq!(
        state.decks.advanced_action_deck, state_before.decks.advanced_action_deck,
        "{context}: AA deck mutated on rejection"
    );
    assert_eq!(
        state.decks.artifact_deck, state_before.decks.artifact_deck,
        "{context}: artifact deck mutated on rejection"
    );
    assert_eq!(
        state.decks.unit_deck, state_before.decks.unit_deck,
        "{context}: unit deck mutated on rejection"
    );
    assert_eq!(
        state.action_epoch, state_before.action_epoch,
        "{context}: action_epoch mutated on rejection"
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
    let mut state = setup_playing_game(vec!["wound", "wound", "march"]);
    place_site(&mut state, SiteType::Village, false, None, None, vec![]);
    state.players[0].flags.insert(PlayerFlags::IS_INTERACTING);
    state.players[0].level = 3; // 2 command slots
    state.players[0].reputation = 2; // +1 blanket bonus
    state.players[0].influence_points = 6; // effective = 7
    state.players[0]
        .units
        .push(make_unit("u_wounded", "peasants", 1, true));
    state.offers.units = vec![
        UnitId::from("peasants"),       // Village, base 4 -> cost 4
        UnitId::from("utem_swordsmen"), // Keep only -> skipped at Village
        UnitId::from("thugs"),          // Village, base 5, reversed rep (+2) -> cost 7
        UnitId::from("herbalist"),      // Village, base 3 -> cost 3
    ];

    let legal = enumerate_legal_actions_with_undo(&state, 0, &UndoStack::new());
    let actual = commerce_actions(&legal.actions);
    let expected = vec![
        LegalAction::InteractSite { healing: 1 },
        LegalAction::InteractSite { healing: 2 },
        LegalAction::HealUnitAtSite {
            unit_instance_id: UnitInstanceId::from("u_wounded"),
        },
        LegalAction::RecruitUnit {
            unit_id: UnitId::from("peasants"),
            offer_index: 0,
            influence_cost: 4,
        },
        LegalAction::RecruitUnit {
            unit_id: UnitId::from("thugs"),
            offer_index: 2,
            influence_cost: 7,
        },
        LegalAction::RecruitUnit {
            unit_id: UnitId::from("herbalist"),
            offer_index: 3,
            influence_cost: 3,
        },
    ];
    assert_eq!(actual, expected);
}

#[test]
fn monastery_commerce_preserves_order_and_costs() {
    let mut state = setup_playing_game(vec!["wound", "wound", "march"]);
    place_site(&mut state, SiteType::Monastery, false, None, None, vec![]);
    state.players[0].flags.insert(PlayerFlags::IS_INTERACTING);
    state.players[0].level = 3; // 2 command slots
    state.players[0].influence_points = 6; // monastery heal = 2/HP (can heal 2), AA = 6
    state.players[0]
        .units
        .push(make_unit("u_wounded", "utem_guardsmen", 2, true));
    state.offers.monastery_advanced_actions = vec![
        CardId::from("crystal_mastery"),
        CardId::from("power_of_crystals"),
    ];
    state.offers.units = vec![
        UnitId::from("peasants"),  // Village only -> skipped
        UnitId::from("herbalist"), // Village/Monastery, cost 3
        UnitId::from("northern_monks"), // Monastery, cost 7 -> unaffordable with 6
    ];

    let legal = enumerate_legal_actions_with_undo(&state, 0, &UndoStack::new());
    let actual = commerce_actions(&legal.actions);
    let expected = vec![
        LegalAction::InteractSite { healing: 1 },
        LegalAction::InteractSite { healing: 2 },
        LegalAction::HealUnitAtSite {
            unit_instance_id: UnitInstanceId::from("u_wounded"),
        },
        LegalAction::LearnAdvancedAction {
            card_id: CardId::from("crystal_mastery"),
            offer_index: 0,
        },
        LegalAction::LearnAdvancedAction {
            card_id: CardId::from("power_of_crystals"),
            offer_index: 1,
        },
        LegalAction::RecruitUnit {
            unit_id: UnitId::from("herbalist"),
            offer_index: 1,
            influence_cost: 3,
        },
    ];
    assert_eq!(actual, expected);
}

#[test]
fn city_commerce_preserves_order_and_costs_for_all_colors() {
    // Blue City: BuySpell (affordable only, in offer order) then RecruitUnit (city-eligible)
    {
        let mut state = setup_playing_game(vec!["march"]);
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
            CardId::from("fireball"),    // Red -> affordable
            CardId::from("restoration"), // Green -> not affordable
            CardId::from("snowstorm"),   // Blue -> affordable via crystal
        ];
        state.offers.units = vec![
            UnitId::from("peasants"), // Village only -> skipped in Blue City
            UnitId::from("scouts"),   // City, cost 4
        ];

        let legal = enumerate_legal_actions_with_undo(&state, 0, &UndoStack::new());
        assert_eq!(
            commerce_actions(&legal.actions),
            vec![
                LegalAction::BuySpell {
                    card_id: CardId::from("fireball"),
                    offer_index: 0,
                    mana_color: BasicManaColor::Red,
                },
                LegalAction::BuySpell {
                    card_id: CardId::from("snowstorm"),
                    offer_index: 2,
                    mana_color: BasicManaColor::Blue,
                },
                LegalAction::RecruitUnit {
                    unit_id: UnitId::from("scouts"),
                    offer_index: 1,
                    influence_cost: 4,
                },
            ]
        );
    }

    // Green City: BuyCityAdvancedAction in offer order, then BuyCityAdvancedActionFromDeck, then RecruitUnit
    {
        let mut state = setup_playing_game(vec!["march"]);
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
        state.offers.advanced_actions = vec![CardId::from("blood_rage"), CardId::from("ice_bolt")];
        state.decks.advanced_action_deck = vec![CardId::from("agility")];
        state.offers.units = vec![UnitId::from("scouts")];

        let legal = enumerate_legal_actions_with_undo(&state, 0, &UndoStack::new());
        assert_eq!(
            commerce_actions(&legal.actions),
            vec![
                LegalAction::BuyCityAdvancedAction {
                    card_id: CardId::from("blood_rage"),
                    offer_index: 0,
                },
                LegalAction::BuyCityAdvancedAction {
                    card_id: CardId::from("ice_bolt"),
                    offer_index: 1,
                },
                LegalAction::BuyCityAdvancedActionFromDeck,
                LegalAction::RecruitUnit {
                    unit_id: UnitId::from("scouts"),
                    offer_index: 0,
                    influence_cost: 4,
                },
            ]
        );
    }

    // Red City: BuyArtifact then RecruitUnit
    {
        let mut state = setup_playing_game(vec!["march"]);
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
        state.decks.artifact_deck = vec![CardId::from("ruby_ring")];
        state.offers.units = vec![UnitId::from("scouts")];

        let legal = enumerate_legal_actions_with_undo(&state, 0, &UndoStack::new());
        assert_eq!(
            commerce_actions(&legal.actions),
            vec![
                LegalAction::BuyArtifact,
                LegalAction::RecruitUnit {
                    unit_id: UnitId::from("scouts"),
                    offer_index: 0,
                    influence_cost: 4,
                },
            ]
        );
    }

    // White City: AddEliteToOffer then RecruitUnit (all unit types, including village-only)
    {
        let mut state = setup_playing_game(vec!["march"]);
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
        state.decks.unit_deck = vec![UnitId::from("altem_mages")];
        state.offers.units = vec![UnitId::from("peasants"), UnitId::from("scouts")];

        let legal = enumerate_legal_actions_with_undo(&state, 0, &UndoStack::new());
        assert_eq!(
            commerce_actions(&legal.actions),
            vec![
                LegalAction::AddEliteToOffer,
                LegalAction::RecruitUnit {
                    unit_id: UnitId::from("peasants"),
                    offer_index: 0,
                    influence_cost: 4,
                },
                LegalAction::RecruitUnit {
                    unit_id: UnitId::from("scouts"),
                    offer_index: 1,
                    influence_cost: 4,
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
    let mut state = setup_playing_game(vec!["march"]);
    let p0 = state.players[0].id.clone();
    let other_player = PlayerId::from("player_other");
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
    state.decks.artifact_deck = vec![CardId::from("ruby_ring")];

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
    assert_eq!(state.players[0].deck[0], CardId::from("ruby_ring"));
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
        let mut state = setup_playing_game(vec!["march"]);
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
        let mut state = setup_playing_game(vec!["march"]);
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

    // 3. Empty unit deck on AddEliteToOffer (must NOT silently consume influence or clear undo)
    {
        let mut state = setup_playing_game(vec!["march"]);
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
        state.decks.unit_deck.clear();

        let mut undo = UndoStack::new();
        undo.save(&state);

        assert_rejected_preserves_state_and_undo(
            &mut state,
            &mut undo,
            &LegalAction::AddEliteToOffer,
            "AddEliteToOffer with empty unit_deck",
        );
    }

    // 4. Missing offer card / wrong offer index on BuyCityAdvancedAction
    {
        let mut state = setup_playing_game(vec!["march"]);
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
        state.offers.advanced_actions = vec![CardId::from("blood_rage")];
        state.decks.advanced_action_deck = vec![CardId::from("agility")];

        let mut undo = UndoStack::new();
        undo.save(&state);

        assert_rejected_preserves_state_and_undo(
            &mut state,
            &mut undo,
            &LegalAction::BuyCityAdvancedAction {
                card_id: CardId::from("ice_bolt"),
                offer_index: 0,
            },
            "BuyCityAdvancedAction missing card from offer",
        );
        assert_rejected_preserves_state_and_undo(
            &mut state,
            &mut undo,
            &LegalAction::BuyCityAdvancedAction {
                card_id: CardId::from("blood_rage"),
                offer_index: 1,
            },
            "BuyCityAdvancedAction out-of-range offer_index",
        );
    }

    // 5. Wrong city color, unconquered city, and post-combat blocking
    {
        let mut state = setup_playing_game(vec!["march"]);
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
        state.decks.artifact_deck = vec![CardId::from("ruby_ring")];
        state.decks.unit_deck = vec![UnitId::from("altem_mages")];
        state.offers.advanced_actions = vec![CardId::from("blood_rage")];
        state.decks.advanced_action_deck = vec![CardId::from("agility")];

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
                card_id: CardId::from("blood_rage"),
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
        let mut state = setup_playing_game(vec!["march"]);
        let p0 = state.players[0].id.clone();
        place_site(&mut state, SiteType::MageTower, true, Some(p0), None, vec![]);
        state.players[0].flags.insert(PlayerFlags::IS_INTERACTING);
        state.players[0].reputation = 2; // +1 unapplied bonus
        state.players[0].influence_points = 10;
        state.players[0].pure_mana.clear();
        state.players[0].crystals = Crystals::default();
        state.offers.spells = vec![CardId::from("fireball")];
        state.decks.spell_deck = vec![CardId::from("snowstorm")];

        let mut undo = UndoStack::new();
        undo.save(&state);

        assert_rejected_preserves_state_and_undo(
            &mut state,
            &mut undo,
            &LegalAction::BuySpell {
                card_id: CardId::from("fireball"),
                offer_index: 0,
                mana_color: BasicManaColor::Red,
            },
            "BuySpell without matching mana",
        );

        // Give Red mana, then reject wrong mana_color, missing offer card, and insufficient influence
        state.players[0].crystals.red = 1;
        assert_rejected_preserves_state_and_undo(
            &mut state,
            &mut undo,
            &LegalAction::BuySpell {
                card_id: CardId::from("fireball"),
                offer_index: 0,
                mana_color: BasicManaColor::Blue,
            },
            "BuySpell with wrong mana color",
        );
        assert_rejected_preserves_state_and_undo(
            &mut state,
            &mut undo,
            &LegalAction::BuySpell {
                card_id: CardId::from("snowstorm"),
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
                card_id: CardId::from("fireball"),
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
                card_id: CardId::from("fireball"),
                offer_index: 0,
                mana_color: BasicManaColor::Red,
            },
            "BuySpell after combat",
        );
    }

    // 2. LearnAdvancedAction: insufficient influence, missing offer, burned monastery
    {
        let mut state = setup_playing_game(vec!["march"]);
        let coord = place_site(&mut state, SiteType::Monastery, false, None, None, vec![]);
        state.players[0].flags.insert(PlayerFlags::IS_INTERACTING);
        state.players[0].reputation = -3; // -1 penalty
        state.players[0].influence_points = 6; // effective 5 < 6
        state.offers.monastery_advanced_actions = vec![CardId::from("crystal_mastery")];

        let mut undo = UndoStack::new();
        undo.save(&state);

        assert_rejected_preserves_state_and_undo(
            &mut state,
            &mut undo,
            &LegalAction::LearnAdvancedAction {
                card_id: CardId::from("crystal_mastery"),
                offer_index: 0,
            },
            "LearnAdvancedAction with negative rep reducing effective influence below 6",
        );

        state.players[0].influence_points = 10;
        assert_rejected_preserves_state_and_undo(
            &mut state,
            &mut undo,
            &LegalAction::LearnAdvancedAction {
                card_id: CardId::from("power_of_crystals"),
                offer_index: 0,
            },
            "LearnAdvancedAction card missing from monastery offer",
        );

        state.map.hexes.get_mut(&coord.key()).unwrap().site.as_mut().unwrap().is_burned = true;
        assert_rejected_preserves_state_and_undo(
            &mut state,
            &mut undo,
            &LegalAction::LearnAdvancedAction {
                card_id: CardId::from("crystal_mastery"),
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
        let mut state = setup_playing_game(vec!["march"]);
        place_site(&mut state, SiteType::Village, false, None, None, vec![]);
        state.players[0].flags.insert(PlayerFlags::IS_INTERACTING);
        state.players[0].reputation = 2; // +1 bonus
        state.players[0].influence_points = 2; // effective 3 < 4 (peasants)
        state.offers.units = vec![UnitId::from("peasants"), UnitId::from("utem_swordsmen")];

        let mut undo = UndoStack::new();
        undo.save(&state);

        assert_rejected_preserves_state_and_undo(
            &mut state,
            &mut undo,
            &LegalAction::RecruitUnit {
                unit_id: UnitId::from("peasants"),
                offer_index: 0,
                influence_cost: 4,
            },
            "RecruitUnit insufficient influence",
        );

        state.players[0].influence_points = 10;
        assert_rejected_preserves_state_and_undo(
            &mut state,
            &mut undo,
            &LegalAction::RecruitUnit {
                unit_id: UnitId::from("peasants"),
                offer_index: 0,
                influence_cost: 1, // forged discount
            },
            "RecruitUnit forged influence_cost mismatch",
        );
        assert_rejected_preserves_state_and_undo(
            &mut state,
            &mut undo,
            &LegalAction::RecruitUnit {
                unit_id: UnitId::from("foresters"),
                offer_index: 0,
                influence_cost: 5,
            },
            "RecruitUnit missing from offer",
        );
        assert_rejected_preserves_state_and_undo(
            &mut state,
            &mut undo,
            &LegalAction::RecruitUnit {
                unit_id: UnitId::from("utem_swordsmen"),
                offer_index: 1,
                influence_cost: 6,
            },
            "RecruitUnit not available at Village",
        );

        // Hero/Thug exclusion
        state.offers.units.push(UnitId::from("thugs"));
        state.players[0]
            .units_recruited_this_interaction
            .push(UnitId::from("hero_blue"));
        assert_rejected_preserves_state_and_undo(
            &mut state,
            &mut undo,
            &LegalAction::RecruitUnit {
                unit_id: UnitId::from("thugs"),
                offer_index: 2,
                influence_cost: 7,
            },
            "RecruitUnit violates hero/thug exclusion",
        );
        state.players[0].units_recruited_this_interaction.clear();

        // Command limit reached (level 1 has 1 slot)
        state.players[0]
            .units
            .push(make_unit("u_existing", "peasants", 1, false));
        assert_rejected_preserves_state_and_undo(
            &mut state,
            &mut undo,
            &LegalAction::RecruitUnit {
                unit_id: UnitId::from("peasants"),
                offer_index: 0,
                influence_cost: 4,
            },
            "RecruitUnit at command limit",
        );
        state.players[0].units.clear();

        // Non-owned Keep blocks recruitment
        place_site(
            &mut state,
            SiteType::Keep,
            true,
            Some(PlayerId::from("other_player")),
            None,
            vec![],
        );
        assert_rejected_preserves_state_and_undo(
            &mut state,
            &mut undo,
            &LegalAction::RecruitUnit {
                unit_id: UnitId::from("utem_swordsmen"),
                offer_index: 1,
                influence_cost: 6,
            },
            "RecruitUnit at Keep owned by another player",
        );

        // Undo snapshot saved before all rejected attempts is still intact and usable
        assert_eq!(undo.depth(), 1);
        assert!(undo.undo().is_some());
    }

    // 2. InteractSite & HealUnitAtSite rejections keep undo stack intact
    {
        let mut state = setup_playing_game(vec!["wound", "march"]);
        place_site(&mut state, SiteType::Village, false, None, None, vec![]);
        state.players[0].flags.insert(PlayerFlags::IS_INTERACTING);
        state.players[0].reputation = -2; // -1 penalty
        state.players[0].influence_points = 3; // effective 2 < 3
        state.players[0]
            .units
            .push(make_unit("u_wounded", "peasants", 1, true));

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
                unit_instance_id: UnitInstanceId::from("u_wounded"),
            },
            "HealUnitAtSite insufficient influence with negative rep",
        );
    }
}

#[test]
fn thugs_negative_rep_execution_matches_enumerated_cost_and_leaves_zero_influence() {
    let mut state = setup_playing_game(vec!["march"]);
    place_site(&mut state, SiteType::Village, false, None, None, vec![]);
    state.players[0].flags.insert(PlayerFlags::IS_INTERACTING);
    state.players[0].reputation = -5; // bonus -3, reversed +3
    state.players[0].influence_points = 2; // reversed effective = 5 == Thugs base 5
    state.offers.units = vec![UnitId::from("thugs")];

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
            unit_id: UnitId::from("thugs"),
            offer_index: 0,
            influence_cost: 0,
        }
    );

    apply_legal_action(&mut state, &mut undo, 0, &recruit, legal.epoch).unwrap();
    assert_eq!(state.players[0].influence_points, 0);
    assert!(state.players[0]
        .flags
        .contains(PlayerFlags::REPUTATION_BONUS_APPLIED_THIS_TURN));
    assert_eq!(state.players[0].units.len(), 1);
    assert_eq!(state.players[0].units[0].unit_id, UnitId::from("thugs"));
    assert!(state.offers.units.is_empty());
}
