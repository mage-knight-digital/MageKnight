//! Behavioral proofs and regression tests for `mk_features::v2`.

use std::collections::{BTreeMap, BTreeSet};

use mk_data::cards::{
    CARD_AGILITY, CARD_AMBUSH, CARD_BANNER_OF_COURAGE, CARD_CRYSTALLIZE, CARD_DETERMINATION,
    CARD_FIREBALL, CARD_IMPROVISATION, CARD_MANA_BOLT, CARD_MANA_DRAW, CARD_MARCH, CARD_PROMISE,
    CARD_RAGE, CARD_STAMINA, CARD_SWIFTNESS, CARD_TRANQUILITY, CARD_WOUND,
};
use mk_data::enemies::{
    ENEMY_CENTAUR_OUTRIDERS, ENEMY_CORRUPTED_PRIESTS, ENEMY_DIGGERS, ENEMY_FIRE_MAGES,
    ENEMY_MINOTAUR, ENEMY_ORC_SKIRMISHERS, ENEMY_ORC_STONETHROWERS, ENEMY_ORC_TRACKER,
    ENEMY_PROWLERS,
};
use mk_data::enemy_piles::format_enemy_token_id;
use mk_data::faction_tokens::{FIRE_GEM, HEALING_HERBS};
use mk_data::ruins_tokens::{all_ruins_token_ids, is_altar_token, is_enemy_token};
use mk_data::scenarios::{
    get_scenario, SCENARIO_FIRST_RECONNAISSANCE_2P, SCENARIO_FULL_CONQUEST_4P,
};
use mk_data::skills::{
    SKILL_ARYTHEA_DARK_PATHS, SKILL_GOLDYX_SOURCE_OPENING, SKILL_KRANG_MASTER_OF_CHAOS,
    SKILL_TOVAK_MANA_OVERLOAD,
};
use mk_data::tactics::TACTIC_EARLY_BIRD;
use mk_data::units::{
    UNIT_FORESTERS, UNIT_ILLUSIONISTS, UNIT_THUGS, UNIT_UTEM_GUARDSMEN,
};
use mk_engine::combat::{execute_enter_combat_entries, CombatEnemyEntry, EnterCombatOptions};
use mk_engine::legal_actions::enumerate_legal_actions;
use mk_engine::legal_actions::explore::open_frontier_tile_slots;
use mk_engine::legal_actions::interactive_player_id;
use mk_engine::setup::{create_multiplayer_game, create_solo_game, place_initial_tiles};
use mk_types::enums::{
    BasicManaColor, CombatContext, CombatPhase, Element, EnemyColor, Faction, Hero, ManaColor,
    RampagingEnemyType, RoundPhase, SiteType, Terrain, TileId, UnitState,
};
use mk_types::hex::{HexCoord, HexEdge};
use mk_types::ids::{
    CardId, CombatInstanceId, EnemyId, EnemyTokenId, FactionTokenId, ModifierId, PlayerId,
    RuinsTokenId, SkillId, SourceDieId, TacticId, UnitId, UnitInstanceId,
};
use mk_types::legal_action::LegalAction;
use mk_types::modifier::{
    ActiveModifier, ModifierDuration, ModifierEffect, ModifierScope, ModifierSource,
    RuleOverride, TerrainOrAll,
};
use mk_types::pending::{
    ActivePending, ChoiceResolution, PendingChoice, PendingTacticDecision,
};
use mk_types::rng::RngState;
use mk_types::state::{
    BannerAttachment, CombatEnemy, CombatEnemyOrigin, DummyPlayer, GameState,
    GhostlyAttackTrigger, GhostlyAttacksState, HexEnemy, HexState, InteractiveCombatRevealStatus,
    InteractiveCombatState, InteractiveSkillPayload, InteractiveSkillPlacement, KeptEnemyToken,
    MasterOfChaosState, OwnedFactionToken, PlayerUnit, PrecomputedDummyTurn, RuinsToken, Site,
    SourceDie, VolkareArmyState, VolkareMovementMode, VolkareState,
};

use super::*;
use crate::{
    FEATURE_ENCODING_VERSION, FEATURE_ENCODING_VERSION_V2, FEATURE_VOCABULARY_VERSION,
};

fn assert_bit_exact_eq(a: &StateFeaturesV2, b: &StateFeaturesV2, ctx: &str) {
    assert_eq!(a.ids, b.ids, "{ctx}: state ids mismatch");
    assert_eq!(a.pool_offsets, b.pool_offsets, "{ctx}: pool_offsets mismatch");
    assert_eq!(a.scalars.len(), b.scalars.len(), "{ctx}: scalars len mismatch");
    let a_bits: Vec<u32> = a.scalars.iter().map(|x| x.to_bits()).collect();
    let b_bits: Vec<u32> = b.scalars.iter().map(|x| x.to_bits()).collect();
    assert_eq!(a_bits, b_bits, "{ctx}: scalar bits mismatch");

    assert_eq!(a.entities.len(), b.entities.len(), "{ctx}: entity count mismatch");
    for (i, (ea, eb)) in a.entities.iter().zip(b.entities.iter()).enumerate() {
        assert_eq!(ea.entity_type, eb.entity_type, "{ctx}: entity[{i}] type mismatch");
        assert_eq!(ea.vocab_ids, eb.vocab_ids, "{ctx}: entity[{i}] vocab_ids mismatch");
        let ea_bits: Vec<u32> = ea.scalars.iter().map(|x| x.to_bits()).collect();
        let eb_bits: Vec<u32> = eb.scalars.iter().map(|x| x.to_bits()).collect();
        assert_eq!(ea_bits, eb_bits, "{ctx}: entity[{i}] ({:?}) scalar bits mismatch", ea.entity_type);
    }
}

fn assert_all_finite_and_bounded(f: &StateFeaturesV2) {
    assert_eq!(f.scalars.len(), STATE_SCALAR_DIM_V2);
    for (i, &v) in f.scalars.iter().enumerate() {
        assert!(v.is_finite(), "global scalar[{i}] not finite: {v}");
        assert!(
            (-5.0..=5.0).contains(&v),
            "global scalar[{i}] out of [-5, 5]: {v}"
        );
    }
    for (ei, ent) in f.entities.iter().enumerate() {
        for (si, &v) in ent.scalars.iter().enumerate() {
            assert!(
                v.is_finite(),
                "entity[{ei}] ({:?}) scalar[{si}] not finite: {v}",
                ent.entity_type
            );
            assert!(
                (-5.0..=5.0).contains(&v),
                "entity[{ei}] ({:?}) scalar[{si}] out of [-5, 5]: {v}",
                ent.entity_type
            );
        }
    }
}

fn sample_altar_ruins_id() -> RuinsTokenId {
    all_ruins_token_ids()
        .into_iter()
        .find(|id| is_altar_token(id.as_str()))
        .expect("altar ruins token exists")
}

fn sample_enemy_ruins_id() -> RuinsTokenId {
    all_ruins_token_ids()
        .into_iter()
        .find(|id| is_enemy_token(id.as_str()))
        .expect("enemy ruins token exists")
}

fn populate_rich_combat_and_map(state: &mut GameState, overseer_idx: usize) {
    state.round_phase = RoundPhase::PlayerTurns;
    let p0_id = state.players[0].id.clone();

    // Add a second countryside hex with unrevealed rampaging enemy + unrevealed ruins + revealed ruins
    let unrev_coord = HexCoord::new(1, -1);
    let rev_coord = HexCoord::new(1, 0);
    if let Some(h) = state.map.hexes.get_mut(&unrev_coord.key()) {
        h.tile_id = TileId::Countryside1;
        h.rampaging_enemies.clear();
        h.rampaging_enemies.push(RampagingEnemyType::OrcMarauder);
        h.enemies.clear();
        h.enemies.push(HexEnemy {
            token_id: EnemyTokenId::from(format_enemy_token_id(ENEMY_PROWLERS, 1)),
            color: EnemyColor::Green,
            is_revealed: false,
        });
        h.ruins_token = Some(RuinsToken {
            token_id: sample_altar_ruins_id(),
            is_revealed: false,
        });
    }
    if let Some(h) = state.map.hexes.get_mut(&rev_coord.key()) {
        h.enemies.clear();
        h.enemies.push(HexEnemy {
            token_id: EnemyTokenId::from(format_enemy_token_id(ENEMY_DIGGERS, 1)),
            color: EnemyColor::Green,
            is_revealed: true,
        });
        h.ruins_token = Some(RuinsToken {
            token_id: sample_enemy_ruins_id(),
            is_revealed: true,
        });
    }
    state.map.walls.insert(HexEdge::new(HexCoord::new(0, 0), rev_coord));

    // Enter combat with visible enemies + a hidden summoner enemy in between
    let diggers_tok = EnemyTokenId::from(format_enemy_token_id(ENEMY_DIGGERS, 1));
    let minotaur_tok = EnemyTokenId::from(format_enemy_token_id(ENEMY_MINOTAUR, 1));
    execute_enter_combat_entries(
        state,
        0,
        &[
            CombatEnemyEntry::encounter_only(diggers_tok, false),
            CombatEnemyEntry::encounter_only(minotaur_tok, false),
        ],
        false,
        None,
        EnterCombatOptions::default(),
    )
    .unwrap();

    if let Some(combat) = state.combat.as_deref_mut() {
        let mut hidden_enemy = combat.enemies[0].clone();
        hidden_enemy.instance_id = CombatInstanceId::from("hidden_summoner_1");
        hidden_enemy.enemy_id = EnemyId::from(ENEMY_FIRE_MAGES);
        hidden_enemy.is_summoner_hidden = true;
        combat.enemies.insert(1, hidden_enemy);

        combat.interactive_combat = Some(InteractiveCombatState {
            overseer_id: state.players[overseer_idx].id.clone(),
            target_enemy_instance_id: combat.enemies[0].instance_id.clone(),
            selected_color: Some(ManaColor::Red),
            reveal_status: InteractiveCombatRevealStatus::AwaitingSelection,
            bonus_fame_settled: false,
        });
    }

    // Active modifiers including ScoutFameBonus for self & other
    state.active_modifiers.push(ActiveModifier {
        id: ModifierId::from("mod_scout_self"),
        source: ModifierSource::Unit {
            unit_index: 0,
            player_id: p0_id.clone(),
        },
        duration: ModifierDuration::Turn,
        scope: ModifierScope::SelfScope,
        effect: ModifierEffect::ScoutFameBonus {
            token_id: EnemyTokenId::from(format_enemy_token_id(ENEMY_PROWLERS, 1)),
            fame: 2,
        },
        created_at_round: 1,
        created_by_player_id: p0_id.clone(),
    });

    // Volkare + Ghostly attacks
    state.volkare = Some(VolkareState {
        position: Some(HexCoord::new(0, 0)),
        movement_mode: VolkareMovementMode::Moving,
        mana_die: ManaColor::Red,
        selected_tactic: Some(TacticId::from(TACTIC_EARLY_BIRD)),
        round_order_token_flipped: false,
        is_defeated: false,
        army: Some(VolkareArmyState {
            level: 3,
            tokens: vec![
                HexEnemy {
                    token_id: EnemyTokenId::from(format_enemy_token_id(ENEMY_DIGGERS, 2)),
                    color: EnemyColor::Green,
                    is_revealed: false,
                },
                HexEnemy {
                    token_id: EnemyTokenId::from(format_enemy_token_id(ENEMY_MINOTAUR, 2)),
                    color: EnemyColor::Brown,
                    is_revealed: true,
                },
            ],
        }),
        deed_deck: vec![CardId::from(CARD_RAGE), CardId::from(CARD_MARCH)],
        deed_discard: vec![CardId::from(CARD_SWIFTNESS)],
        indecisive_unit_marks: vec![Some(ManaColor::Blue)],
        extra_hero_skills: vec![],
        slowdown_kills: 0,
        pending_turn: None,
    });
    state.ghostly_attacks = Some(GhostlyAttacksState {
        brown_token: Some(EnemyTokenId::from(format_enemy_token_id(ENEMY_MINOTAUR, 1))),
        red_token: Some(EnemyTokenId::from(format_enemy_token_id(ENEMY_FIRE_MAGES, 1))),
        pending_turn_triggers: BTreeMap::from([(0, GhostlyAttackTrigger::Brown)]),
        queued_attacks: BTreeMap::new(),
    });
}

fn mutate_all_13_hidden_categories(state: &mut GameState, viewer_idx: usize) {
    // 1. state.rng
    state.rng = RngState::new(999_999);
    state.rng.counter = 777;

    // 2. player.deck and player.discard order (preserving multisets)
    {
        let p = &mut state.players[viewer_idx];
        p.deck.reverse();
        p.discard.reverse();
    }

    // 3. state.dummy_player.deck order & precomputed_turns
    if let Some(ref mut dummy) = state.dummy_player {
        dummy.deck.reverse();
        dummy.precomputed_turns = vec![PrecomputedDummyTurn {
            cards_flipped: 3,
            bonus_flipped: 2,
            matched_color: Some(BasicManaColor::Red),
            deck_remaining_after: dummy.deck.len().saturating_sub(5),
        }];
    }

    // 4. state.map.tile_deck.{countryside, core} order/IDs (preserving countryside, non-city core, city counts) & city_colors
    let cs_count = state.map.tile_deck.countryside.len();
    state.map.tile_deck.countryside = [
        TileId::Countryside2,
        TileId::Countryside3,
        TileId::Countryside4,
        TileId::Countryside5,
        TileId::Countryside6,
        TileId::Countryside7,
        TileId::Countryside8,
        TileId::Countryside9,
        TileId::Countryside10,
        TileId::Countryside11,
        TileId::Countryside12,
    ]
    .into_iter()
    .cycle()
    .take(cs_count)
    .collect();

    let non_city_core_count = state
        .map
        .tile_deck
        .core
        .iter()
        .filter(|&&t| !mk_data::tiles::is_city_tile(t))
        .count();
    let city_core_count = state.map.tile_deck.core.len() - non_city_core_count;
    let mut new_core: Vec<TileId> = [TileId::Core5GreenCity, TileId::Core6BlueCity, TileId::Core7WhiteCity, TileId::Core8RedCity]
        .into_iter()
        .cycle()
        .take(city_core_count)
        .collect();
    new_core.extend(
        [TileId::Core1, TileId::Core2, TileId::Core3, TileId::Core4]
            .into_iter()
            .cycle()
            .take(non_city_core_count),
    );
    state.map.tile_deck.core = new_core;
    state.map.tile_deck.city_colors.reverse();

    // 5. state.decks.* contents/order (preserving lengths)
    for c in &mut state.decks.spell_deck {
        *c = CardId::from(CARD_MANA_BOLT);
    }
    state.decks.spell_deck.reverse();
    for c in &mut state.decks.advanced_action_deck {
        *c = CardId::from(CARD_AGILITY);
    }
    state.decks.advanced_action_deck.reverse();
    for c in &mut state.decks.artifact_deck {
        *c = CardId::from(CARD_BANNER_OF_COURAGE);
    }
    for u in &mut state.decks.unit_deck {
        *u = UnitId::from(UNIT_UTEM_GUARDSMEN);
    }
    for u in &mut state.decks.elite_unit_deck {
        *u = UnitId::from(UNIT_ILLUSIONISTS);
    }

    // 6. state.enemy_tokens.*_draw, state.ruins_tokens.draw, state.faction_tokens.*_draw
    state.enemy_tokens.green_draw = vec![EnemyTokenId::from(format_enemy_token_id(ENEMY_ORC_TRACKER, 2))];
    state.enemy_tokens.brown_draw = vec![EnemyTokenId::from(format_enemy_token_id(ENEMY_MINOTAUR, 2))];
    state.enemy_tokens.red_draw.reverse();
    state.ruins_tokens.draw = vec![sample_enemy_ruins_id()];
    state.faction_tokens.elementalist_draw = vec![FactionTokenId::from(HEALING_HERBS)];
    state.faction_tokens.dark_crusaders_draw = vec![FactionTokenId::from(FIRE_GEM)];

    // 7. Unrevealed HexEnemy.token_id (swap to an enemy WITH Ambush + Elementalist faction!)
    // 8. Unrevealed RuinsToken.token_id
    for hex in state.map.hexes.values_mut() {
        for enemy in &mut hex.enemies {
            if !enemy.is_revealed {
                enemy.token_id = EnemyTokenId::from(format_enemy_token_id(
                    ENEMY_CENTAUR_OUTRIDERS,
                    1,
                ));
            }
        }
        if let Some(ref mut rt) = hex.ruins_token {
            if !rt.is_revealed {
                rt.token_id = sample_enemy_ruins_id();
            }
        }
    }

    // 9. combat.enemies entries with is_summoner_hidden == true
    // 10. combat.interactive_combat.selected_color when reveal_status != Revealed && player.id != overseer_id
    let viewer_id = state.players[viewer_idx].id.clone();
    if let Some(combat) = state.combat.as_deref_mut() {
        for enemy in &mut combat.enemies {
            if enemy.is_summoner_hidden {
                enemy.enemy_id = EnemyId::from(ENEMY_ORC_STONETHROWERS);
                enemy.is_blocked = !enemy.is_blocked;
            }
        }
        if let Some(ref mut ic) = combat.interactive_combat {
            if ic.reveal_status != InteractiveCombatRevealStatus::Revealed
                && ic.overseer_id != viewer_id
            {
                ic.selected_color = Some(ManaColor::Green);
            }
        }
    }

    // 11. Other players' hand, deck, discard, drafted_aa_cards contents (preserving lengths) & private pending
    // 12. Other players' ModifierEffect::ScoutFameBonus
    let mut other_ids = Vec::new();
    for (idx, p) in state.players.iter_mut().enumerate() {
        if idx == viewer_idx {
            continue;
        }
        other_ids.push(p.id.clone());
        for c in &mut p.hand {
            *c = CardId::from(CARD_WOUND);
        }
        for c in &mut p.deck {
            *c = CardId::from(CARD_CRYSTALLIZE);
        }
        for c in &mut p.discard {
            *c = CardId::from(CARD_TRANQUILITY);
        }
        for c in &mut p.drafted_aa_cards {
            *c = CardId::from(CARD_AMBUSH);
        }
        if p.pending.active.is_some() {
            p.pending.active = Some(ActivePending::TacticDecision(
                PendingTacticDecision::Preparation {
                    deck_snapshot: vec![CardId::from(CARD_FIREBALL)],
                },
            ));
        }
    }
    for oid in other_ids {
        state.active_modifiers.push(ActiveModifier {
            id: ModifierId::from("mod_scout_other"),
            source: ModifierSource::Unit {
                unit_index: 0,
                player_id: oid.clone(),
            },
            duration: ModifierDuration::Turn,
            scope: ModifierScope::SelfScope,
            effect: ModifierEffect::ScoutFameBonus {
                token_id: EnemyTokenId::from(format_enemy_token_id(ENEMY_ORC_TRACKER, 1)),
                fame: 5,
            },
            created_at_round: 1,
            created_by_player_id: oid,
        });
    }

    // 13. remaining_hero_skills, volkare.deed_deck, unrevealed volkare.army.tokens, ghostly_attacks hidden fields
    state.players[viewer_idx].remaining_hero_skills.reverse();
    if let Some(ref mut v) = state.volkare {
        for c in &mut v.deed_deck {
            *c = CardId::from(CARD_PROMISE);
        }
        v.deed_deck.reverse();
        if let Some(ref mut army) = v.army {
            for tok in &mut army.tokens {
                if !tok.is_revealed {
                    tok.token_id =
                        EnemyTokenId::from(format_enemy_token_id(ENEMY_CORRUPTED_PRIESTS, 1));
                }
            }
        }
    }
    if let Some(ref mut ga) = state.ghostly_attacks {
        ga.brown_token = Some(EnemyTokenId::from(format_enemy_token_id(ENEMY_CORRUPTED_PRIESTS, 2)));
        ga.red_token = Some(EnemyTokenId::from(format_enemy_token_id(ENEMY_MINOTAUR, 1)));
        ga.pending_turn_triggers
            .insert(0, GhostlyAttackTrigger::Both);
    }
}

#[test]
fn proof1_13_category_bit_exact_hidden_info_invariance_solo_and_multiplayer() {
    // 1. Solo Conquest state with dummy player + hidden ambush variant test
    for ambush_variant in [false, true] {
        let mut solo = create_solo_game(42, Hero::Arythea);
        place_initial_tiles(&mut solo);
        solo.scenario_config.ambush_variant = ambush_variant;
        solo.scenario_config.ambush_non_setup_rampaging = true;
        solo.players[0].discard = vec![
            CardId::from(CARD_MARCH),
            CardId::from(CARD_RAGE),
            CardId::from(CARD_SWIFTNESS),
        ];
        solo.players[0].units.push(PlayerUnit {
            instance_id: UnitInstanceId::from("unit_0"),
            unit_id: UnitId::from(UNIT_FORESTERS),
            level: 1,
            state: UnitState::Ready,
            wounded: false,
            poisoned: false,
            used_resistance_this_combat: false,
            used_ability_indices: Vec::new(),
            mana_token: None,
        });
        solo.dummy_player = Some(DummyPlayer {
            hero: Hero::Tovak,
            deck: vec![
                CardId::from(CARD_MARCH),
                CardId::from(CARD_RAGE),
                CardId::from(CARD_STAMINA),
                CardId::from(CARD_MANA_DRAW),
            ],
            discard: vec![CardId::from(CARD_DETERMINATION)],
            crystals: BTreeMap::from([(BasicManaColor::Blue, 2), (BasicManaColor::Red, 1)]),
            precomputed_turns: vec![],
            current_turn_index: 0,
        });
        populate_rich_combat_and_map(&mut solo, 0);
        // Set overseer to another player ID in solo test to exercise category 10 as well
        if let Some(ref mut combat) = solo.combat {
            if let Some(ref mut ic) = combat.interactive_combat {
                ic.overseer_id = PlayerId::from("external_overseer");
            }
        }

        let (before, _) = encode_state_v2(&solo, 0);
        assert_all_finite_and_bounded(&before);

        let mut mutated = solo.clone();
        mutate_all_13_hidden_categories(&mut mutated, 0);
        let (after, _) = encode_state_v2(&mut mutated, 0);
        assert_bit_exact_eq(
            &before,
            &after,
            &format!("solo ambush_variant={ambush_variant}"),
        );
    }

    // 2. 2-player & 4-player states (with opponent hands/decks/pending + ScoutFameBonus + non-overseer)
    // Place player 1 on an adjacent non-multi-hero hex (0, -1) so `evaluate_move_step`
    // exercises `find_provoked_rampaging_enemies` Pass 2 against the unrevealed rampager at (1, -1).
    let mut mp = create_multiplayer_game(
        77,
        &[Hero::Arythea, Hero::Tovak, Hero::Goldyx, Hero::Norowas],
        get_scenario(SCENARIO_FULL_CONQUEST_4P).unwrap(),
        SCENARIO_FULL_CONQUEST_4P,
    );
    place_initial_tiles(&mut mp);
    mp.players[1].position = Some(HexCoord::new(0, -1));
    mp.players[1].drafted_aa_cards = vec![CardId::from(CARD_FIREBALL)];
    mp.players[1].discard = vec![CardId::from(CARD_IMPROVISATION), CardId::from(CARD_PROMISE)];
    mp.players[1].pending.active = Some(ActivePending::Choice(PendingChoice {
        card_id: Some(CardId::from(CARD_MARCH)),
        skill_id: None,
        unit_instance_id: None,
        options: vec![],
        continuation: vec![],
        movement_bonus_applied: false,
        resolution: ChoiceResolution::Standard,
    }));
    populate_rich_combat_and_map(&mut mp, 1);

    let (before_mp, _) = encode_state_v2(&mp, 0);
    assert_all_finite_and_bounded(&before_mp);

    let mut mutated_mp = mp.clone();
    mutate_all_13_hidden_categories(&mut mutated_mp, 0);
    let (after_mp, _) = encode_state_v2(&mut mutated_mp, 0);
    assert_bit_exact_eq(&before_mp, &after_mp, "4p multiplayer viewer=0");
}

#[test]
fn proof2_spatial_entity_index_map_hidden_summoner_and_dist1_only_move_eval() {
    let mut state = create_multiplayer_game(
        123,
        &[Hero::Krang, Hero::Braevalar],
        get_scenario(SCENARIO_FIRST_RECONNAISSANCE_2P).unwrap(),
        SCENARIO_FIRST_RECONNAISSANCE_2P,
    );
    place_initial_tiles(&mut state);
    state.round_phase = RoundPhase::PlayerTurns;
    state.players[0].position = Some(HexCoord::new(0, 0));
    state.players[0].discard = vec![
        CardId::from(CARD_MARCH),
        CardId::from(CARD_MARCH),
        CardId::from(CARD_RAGE),
    ];
    state.players[0].play_area = vec![CardId::from(CARD_SWIFTNESS)];
    state.players[0].skills = vec![
        SkillId::from(SKILL_KRANG_MASTER_OF_CHAOS),
        SkillId::from(SKILL_ARYTHEA_DARK_PATHS),
    ];
    state.players[0].master_of_chaos_state = Some(MasterOfChaosState {
        position: ManaColor::Blue,
        free_rotate_available: true,
    });
    state.players[0].faction_tokens.push(OwnedFactionToken {
        token_id: FactionTokenId::from(FIRE_GEM),
        acquired_this_turn: false,
    });
    state.players[0].kept_enemy_tokens.push(KeptEnemyToken {
        enemy_id: EnemyId::from(ENEMY_DIGGERS),
        token_id: None,
        name: ENEMY_DIGGERS.to_string(),
        attack: 3,
        attack_element: Element::Physical,
        armor: 3,
    });
    state.players[0].units.push(PlayerUnit {
        instance_id: UnitInstanceId::from("u_guard"),
        unit_id: UnitId::from(UNIT_UTEM_GUARDSMEN),
        level: 1,
        state: UnitState::Ready,
        wounded: false,
        poisoned: false,
        used_resistance_this_combat: false,
        used_ability_indices: Vec::new(),
        mana_token: None,
    });
    state.players[0].attached_banners.push(BannerAttachment {
        banner_id: CardId::from(CARD_BANNER_OF_COURAGE),
        unit_instance_id: UnitInstanceId::from("u_guard"),
        is_used_this_round: false,
    });
    state.interactive_skill_center.push(InteractiveSkillPlacement {
        skill_id: SkillId::from(SKILL_TOVAK_MANA_OVERLOAD),
        owner_id: state.players[1].id.clone(),
        placement_turn: 1,
        payload: InteractiveSkillPayload::ManaOverload {
            marked_color: ManaColor::Red,
        },
    });
    state.offers.common_skills = vec![SkillId::from(SKILL_GOLDYX_SOURCE_OPENING)];
    state.offers.artifacts = vec![CardId::from(CARD_BANNER_OF_COURAGE)];

    // Add a Forest hex at dist == 1 and another Forest hex at dist == 2,
    // plus a TerrainCost modifier on Forest (cost -2, min 1).
    let dist1_forest = HexCoord::new(1, -1); // NE of (0,0) -> Forest on StartingA
    let dist2_forest = HexCoord::new(2, -1);
    state.map.hexes.insert(
        dist2_forest.key(),
        HexState {
            coord: dist2_forest,
            terrain: Terrain::Forest,
            tile_id: TileId::Countryside1,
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
            rampaging_enemies: Default::default(),
            enemies: Default::default(),
            ruins_token: None,
            shield_tokens: Vec::new(),
        },
    );
    state.active_modifiers.push(ActiveModifier {
        id: ModifierId::from("forest_mod"),
        source: ModifierSource::Card {
            card_id: CardId::from(CARD_MARCH),
            player_id: state.players[0].id.clone(),
        },
        duration: ModifierDuration::Turn,
        scope: ModifierScope::SelfScope,
        effect: ModifierEffect::TerrainCost {
            terrain: TerrainOrAll::Specific(Terrain::Forest),
            amount: -2,
            minimum: 1,
            replace_cost: None,
            coordinate: None,
        },
        created_at_round: 1,
        created_by_player_id: state.players[0].id.clone(),
    });

    // Combat with 3 raw enemies where raw idx 1 is is_summoner_hidden
    state.combat = Some(Box::new(mk_types::state::CombatState {
        phase: CombatPhase::Block,
        enemies: vec![
            CombatEnemy {
                instance_id: CombatInstanceId::from("e_vis_0"),
                enemy_id: EnemyId::from(ENEMY_DIGGERS),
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
            },
            CombatEnemy {
                instance_id: CombatInstanceId::from("e_hid_1"),
                enemy_id: EnemyId::from(ENEMY_MINOTAUR),
                is_blocked: false,
                is_defeated: false,
                damage_assigned: false,
                is_required_for_conquest: false,
                summoned_by_instance_id: None,
                is_summoner_hidden: true,
                attacks_blocked: vec![false],
                attacks_damage_assigned: vec![false],
                attacks_cancelled: vec![false],
                origin: CombatEnemyOrigin::EncounterOnly { token_id: None },
            },
            CombatEnemy {
                instance_id: CombatInstanceId::from("e_vis_2"),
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
            },
        ],
        ..Default::default()
    }));

    let (features, map) = encode_state_v2(&state, 0);
    assert_all_finite_and_bounded(&features);

    // Pool offset invariants
    assert_eq!(features.pool_offsets[0], 0);
    assert_eq!(
        features.pool_offsets[NUM_POOLS_V2] as usize,
        features.entities.len()
    );
    for p in 0..NUM_POOLS_V2 {
        let start = features.pool_offsets[p] as usize;
        let end = features.pool_offsets[p + 1] as usize;
        assert!(start <= end);
        for ent in &features.entities[start..end] {
            assert_eq!(ent.entity_type, EntityType::ALL[p]);
        }
    }

    // Hex & Frontier index map exactness
    assert_eq!(map.hex_by_coord.len(), state.map.hexes.len());
    for (coord, &idx) in &map.hex_by_coord {
        assert_eq!(features.entities[idx].entity_type, EntityType::Hex);
        assert!(state.map.hexes.contains_key(&coord.key()));
    }
    let expected_frontier: BTreeSet<HexCoord> =
        open_frontier_tile_slots(&state).into_iter().map(|s| s.coord).collect();
    let mapped_frontier: BTreeSet<HexCoord> = map.frontier_by_coord.keys().copied().collect();
    assert_eq!(mapped_frontier, expected_frontier);

    // dist == 1 ONLY evaluate_move_step: dist1 Forest cost=1 (3-2=1), dist2 Forest cost=3 (Day Forest base cost)
    let idx_d1 = map.hex_by_coord[&dist1_forest];
    let idx_d2 = map.hex_by_coord[&dist2_forest];
    assert!(
        (features.entities[idx_d1].scalars[6] - 0.1).abs() < 1e-6,
        "dist == 1 Forest must reflect evaluate_move_step cost 1 (0.1), got {}",
        features.entities[idx_d1].scalars[6]
    );
    assert!(
        (features.entities[idx_d2].scalars[6] - 0.3).abs() < 1e-6,
        "dist > 1 Forest must use O(1) get_terrain_cost 3 (0.3), got {}",
        features.entities[idx_d2].scalars[6]
    );

    // Hand / Deck / Discard / PlayArea / Unit / Skill / Offer / OtherPlayer index map exactness
    assert_eq!(map.hand_by_index.len(), state.players[0].hand.len());
    for &idx in &map.hand_by_index {
        assert_eq!(features.entities[idx].entity_type, EntityType::HandCard);
    }
    for card_id in &state.players[0].deck {
        let deck_idx = map.deck_by_card_id[card_id.as_str()];
        assert_eq!(features.entities[deck_idx].entity_type, EntityType::DeckCard);
    }
    assert_eq!(map.play_area_by_index.len(), state.players[0].play_area.len());
    for &pa_idx in &map.play_area_by_index {
        assert_eq!(
            features.entities[pa_idx].entity_type,
            EntityType::PlayAreaOrModifier
        );
    }
    let march_discard_idx = map.discard_by_card_id[CARD_MARCH];
    assert_eq!(features.entities[march_discard_idx].entity_type, EntityType::DiscardCard);
    assert!((features.entities[march_discard_idx].scalars[59] - 2.0 / 20.0).abs() < 1e-6);

    let unit_idx = map.unit_by_instance_id["u_guard"];
    assert_eq!(features.entities[unit_idx].entity_type, EntityType::Unit);
    assert!(features.entities[unit_idx].vocab_ids[1] > 0, "attached banner vocab ID");

    assert!(map.own_skill_by_id.contains_key(SKILL_KRANG_MASTER_OF_CHAOS));
    assert!(map
        .interactive_skill_by_owner_and_id
        .contains_key(&(state.players[1].id.as_str().to_string(), SKILL_TOVAK_MANA_OVERLOAD.to_string())));
    assert!(map
        .offer_by_kind_and_index
        .contains_key(&(OfferKind::CommonSkill, 0)));
    assert!(map
        .offer_by_kind_and_index
        .contains_key(&(OfferKind::Artifact, 0)));

    // combat_enemy_by_raw_idx skips is_summoner_hidden cleanly
    assert_eq!(map.combat_enemy_by_raw_idx.len(), 3);
    let vis0 = map.combat_enemy_by_raw_idx[0].expect("raw 0 visible");
    assert!(map.combat_enemy_by_raw_idx[1].is_none(), "raw 1 hidden");
    let vis2 = map.combat_enemy_by_raw_idx[2].expect("raw 2 visible");
    assert_eq!(vis2, vis0 + 1);
    assert_eq!(map.combat_enemy_by_instance_id["e_vis_0"], vis0);
    assert_eq!(map.combat_enemy_by_instance_id["e_vis_2"], vis2);
    assert!(!map.combat_enemy_by_instance_id.contains_key("e_hid_1"));

    assert_eq!(
        map.other_player_by_id[state.players[1].id.as_str()],
        features.pool_offsets[EntityType::OtherPlayer.index()] as usize
    );
}

#[test]
fn proof3_multi_participant_interactive_player_id_perspective() {
    let mut state = create_multiplayer_game(
        55,
        &[Hero::Arythea, Hero::Tovak],
        get_scenario(SCENARIO_FIRST_RECONNAISSANCE_2P).unwrap(),
        SCENARIO_FIRST_RECONNAISSANCE_2P,
    );
    place_initial_tiles(&mut state);
    state.round_phase = RoundPhase::PlayerTurns;
    state.current_player_index = 0; // active_player_id == player_0

    // Case A: player 1 has an immediate blocking pending choice (e.g. PlunderDecision)
    state.players[1].hand = vec![CardId::from(CARD_FIREBALL), CardId::from(CARD_MANA_BOLT)];
    state.players[1].pending.active = Some(ActivePending::PlunderDecision);

    assert_eq!(interactive_player_id(&state), Some(&state.players[1].id));

    let (p0_obs, p0_map) = encode_state_v2(&state, 0);
    let (p1_obs, p1_map) = encode_state_v2(&state, 1);

    // is_interactive is scalar index 99 in build_state_scalars (47 + 11 + 40 = 98? Let's locate dynamically or verify exact offset!)
    // Let's verify exact offset via SCENARIO_META_DIM(47) + MANA_SOURCE_DIM(11) + 40 = 98 (0-based: 4+2+3+3+4+7+6+7+4 = 40 -> index 47+11+40 = 98)
    const IS_INTERACTIVE_IDX: usize = 47 + 11 + 40;
    const IS_ACTIVE_IDX: usize = IS_INTERACTIVE_IDX + 1;

    assert_eq!(p0_obs.scalars[IS_INTERACTIVE_IDX], 0.0, "p0 is not interactive");
    assert_eq!(p0_obs.scalars[IS_ACTIVE_IDX], 1.0, "p0 is active");
    assert_eq!(p1_obs.scalars[IS_INTERACTIVE_IDX], 1.0, "p1 is interactive");
    assert_eq!(p1_obs.scalars[IS_ACTIVE_IDX], 0.0, "p1 is not active");

    // In p0's OtherPlayer token for p1: is_interactive == 1.0, is_active == 0.0, hand_count == 2/20
    let p1_in_p0 = &p0_obs.entities[p0_map.other_player_by_id[state.players[1].id.as_str()]];
    assert_eq!(p1_in_p0.scalars[56], 1.0);
    assert_eq!(p1_in_p0.scalars[57], 0.0);
    // In p1's OtherPlayer token for p0: is_interactive == 0.0, is_active == 1.0
    let p0_in_p1 = &p1_obs.entities[p1_map.other_player_by_id[state.players[0].id.as_str()]];
    assert_eq!(p0_in_p1.scalars[56], 0.0);
    assert_eq!(p0_in_p1.scalars[57], 1.0);

    // Case B: Interactive Combat overseer color visibility
    state.players[1].pending.active = None;
    let diggers_tok = EnemyTokenId::from(format_enemy_token_id(ENEMY_DIGGERS, 1));
    execute_enter_combat_entries(
        &mut state,
        0,
        &[CombatEnemyEntry::encounter_only(diggers_tok, false)],
        false,
        None,
        EnterCombatOptions::default(),
    )
    .unwrap();
    state.combat.as_deref_mut().unwrap().interactive_combat = Some(InteractiveCombatState {
        overseer_id: state.players[1].id.clone(),
        target_enemy_instance_id: state.combat.as_ref().unwrap().enemies[0].instance_id.clone(),
        selected_color: Some(ManaColor::Blue),
        reveal_status: InteractiveCombatRevealStatus::AwaitingSelection,
        bonus_fame_settled: false,
    });
    assert_eq!(interactive_player_id(&state), Some(&state.players[1].id));

    let (p0_ic, _) = encode_state_v2(&state, 0);
    let (p1_ic, _) = encode_state_v2(&state, 1);
    assert_eq!(p0_ic.scalars[IS_INTERACTIVE_IDX], 0.0);
    assert_eq!(p1_ic.scalars[IS_INTERACTIVE_IDX], 1.0);

    // Interactive combat selected_color starts at 47 + 11 + 54 + 34 + 6 = 152 (Blue = 153)
    const IC_BLUE_IDX: usize = 47 + 11 + 54 + 34 + 6 + 1;
    assert_eq!(p0_ic.scalars[IC_BLUE_IDX], 0.0, "non-overseer must NOT see selected_color");
    assert_eq!(p1_ic.scalars[IC_BLUE_IDX], 1.0, "overseer MUST see selected_color");
}

#[test]
fn edge_cases_degenerate_and_large_4p_no_truncation_and_version_pins() {
    assert_eq!(FEATURE_ENCODING_VERSION, 6);
    assert_eq!(FEATURE_ENCODING_VERSION_V2, 7);
    assert_eq!(FEATURE_VOCABULARY_VERSION, 31);
    assert_eq!(STATE_SCALAR_DIM_V2, 188);
    assert_eq!(ENTITY_SCALAR_DIM_V2, 64);
    assert_eq!(NUM_ENTITY_TYPES_V2, 11);
    assert_eq!(NUM_POOLS_V2, 11);

    // 1. Degenerate empty state: 0 frontier slots, empty hand, empty offers, position None
    let mut empty = create_solo_game(1, Hero::Tovak);
    empty.players[0].position = None;
    empty.players[0].hand.clear();
    empty.players[0].deck.clear();
    empty.players[0].discard.clear();
    empty.offers.units.clear();
    empty.offers.spells.clear();
    empty.offers.advanced_actions.clear();
    empty.map.tile_slots.clear();
    empty.map.tile_deck.countryside.clear();
    empty.map.tile_deck.core.clear();

    let (empty_obs, empty_map) = encode_state_v2(&empty, 0);
    assert_all_finite_and_bounded(&empty_obs);
    assert!(empty_map.frontier_by_coord.is_empty());
    assert!(empty_map.hand_by_index.is_empty());
    assert!(empty_map.offer_by_kind_and_index.is_empty());

    // 2. Large 4-player state > 160 entities with zero truncation
    let mut large = create_multiplayer_game(
        9,
        &[Hero::Arythea, Hero::Tovak, Hero::Goldyx, Hero::Norowas],
        get_scenario(SCENARIO_FULL_CONQUEST_4P).unwrap(),
        SCENARIO_FULL_CONQUEST_4P,
    );
    place_initial_tiles(&mut large);
    // Add 140 extra revealed hexes to guarantee > 160 entities total
    for q in 10..24 {
        for r in 0..10 {
            let coord = HexCoord::new(q, r);
            large.map.hexes.insert(
                coord.key(),
                HexState {
                    coord,
                    terrain: Terrain::Plains,
                    tile_id: TileId::Countryside1,
                    site: None,
                    rampaging_enemies: Default::default(),
                    enemies: Default::default(),
                    ruins_token: None,
                    shield_tokens: Vec::new(),
                },
            );
        }
    }
    let (large_obs, large_map) = encode_state_v2(&large, 2);
    assert_all_finite_and_bounded(&large_obs);
    assert!(
        large_obs.entities.len() > 160,
        "expected > 160 entities without truncation, got {}",
        large_obs.entities.len()
    );
    assert_eq!(large_map.hex_by_coord.len(), large.map.hexes.len());
    assert_eq!(large_map.other_player_by_id.len(), 3);

    // 3. Source dice budget edge cases (SourceBlocked vs ExtraSourceDie)
    let mut budget_state = create_solo_game(10, Hero::Goldyx);
    place_initial_tiles(&mut budget_state);
    budget_state.source.dice = vec![
        SourceDie {
            id: SourceDieId::from("d0"),
            color: ManaColor::Red,
            is_depleted: false,
            taken_by_player_id: None,
        },
        SourceDie {
            id: SourceDieId::from("d1"),
            color: ManaColor::Gold,
            is_depleted: false,
            taken_by_player_id: None,
        },
    ];
    let (base_budget, _) = encode_state_v2(&budget_state, 0);
    // SourceDiceBudget total_remaining is at 47 + 9 = 56, normal_remaining at 57
    assert!((base_budget.scalars[56] - 0.2).abs() < 1e-6);

    budget_state.active_modifiers.push(ActiveModifier {
        id: ModifierId::from("src_open"),
        source: ModifierSource::Skill {
            skill_id: SkillId::from(SKILL_GOLDYX_SOURCE_OPENING),
            player_id: budget_state.players[0].id.clone(),
        },
        duration: ModifierDuration::Turn,
        scope: ModifierScope::SelfScope,
        effect: ModifierEffect::RuleOverride {
            rule: RuleOverride::ExtraSourceDie,
        },
        created_at_round: 1,
        created_by_player_id: budget_state.players[0].id.clone(),
    });
    let (extra_budget, _) = encode_state_v2(&budget_state, 0);
    assert!((extra_budget.scalars[56] - 0.4).abs() < 1e-6);
    assert!((extra_budget.scalars[57] - 0.2).abs() < 1e-6);

    budget_state.active_modifiers.push(ActiveModifier {
        id: ModifierId::from("src_blk"),
        source: ModifierSource::Card {
            card_id: CardId::from(CARD_MARCH),
            player_id: budget_state.players[0].id.clone(),
        },
        duration: ModifierDuration::Turn,
        scope: ModifierScope::SelfScope,
        effect: ModifierEffect::RuleOverride {
            rule: RuleOverride::SourceBlocked,
        },
        created_at_round: 1,
        created_by_player_id: budget_state.players[0].id.clone(),
    });
    let (blocked_budget, _) = encode_state_v2(&budget_state, 0);
    assert_eq!(blocked_budget.scalars[56], 0.0);
    assert_eq!(blocked_budget.scalars[57], 0.0);
}

#[test]
fn edge_cases_frontier_explore_parity_and_maze_unit_and_multi_attack_enemy() {
    let mut state = create_solo_game(33, Hero::Norowas);
    place_initial_tiles(&mut state);
    state.round_phase = RoundPhase::PlayerTurns;
    state.players[0].move_points = 10;
    state.players[0].position = Some(HexCoord::new(1, -1));

    // Check open_frontier_tile_slots matches LegalAction::Explore targets near player
    let legal = enumerate_legal_actions(&state, 0);
    let legal_explore_coords: BTreeSet<HexCoord> = legal
        .actions
        .iter()
        .filter_map(|a| match a {
            LegalAction::Explore { target_center } => Some(*target_center),
            _ => None,
        })
        .collect();
    let frontier_placeable: BTreeSet<HexCoord> = open_frontier_tile_slots(&state)
        .into_iter()
        .filter(|s| s.can_place_next_tile)
        .map(|s| s.coord)
        .collect();
    for coord in &legal_explore_coords {
        assert!(
            frontier_placeable.contains(coord),
            "LegalAction::Explore target {coord:?} missing from open_frontier_tile_slots"
        );
    }

    // Multi-attack enemy (Orc Skirmishers) + FactionLeader + Maze unit restriction + Bonds of Loyalty
    state.players[0].units.push(PlayerUnit {
        instance_id: UnitInstanceId::from("u_thugs"),
        unit_id: UnitId::from(UNIT_THUGS),
        level: 2,
        state: UnitState::Ready,
        wounded: true,
        poisoned: true,
        used_resistance_this_combat: false,
        used_ability_indices: vec![0],
        mana_token: None,
    });
    state.players[0].units.push(PlayerUnit {
        instance_id: UnitInstanceId::from("u_bonds"),
        unit_id: UnitId::from(UNIT_FORESTERS),
        level: 1,
        state: UnitState::Ready,
        wounded: false,
        poisoned: false,
        used_resistance_this_combat: false,
        used_ability_indices: vec![],
        mana_token: None,
    });
    state.players[0].bonds_of_loyalty_unit_instance_id = Some(UnitInstanceId::from("u_bonds"));

    let leader_id = mk_data::faction_leaders::leader_id_for_faction(Faction::Elementalist);
    state.combat = Some(Box::new(mk_types::state::CombatState {
        phase: CombatPhase::AssignDamage,
        combat_context: CombatContext::MazeOrLabyrinth,
        units_allowed: true,
        allowed_unit_instance_id: Some(UnitInstanceId::from("u_thugs")),
        enemies: vec![
            CombatEnemy {
                instance_id: CombatInstanceId::from("e_skirm"),
                enemy_id: EnemyId::from(ENEMY_ORC_SKIRMISHERS),
                is_blocked: false,
                is_defeated: false,
                damage_assigned: false,
                is_required_for_conquest: true,
                summoned_by_instance_id: None,
                is_summoner_hidden: false,
                attacks_blocked: vec![true, false],
                attacks_damage_assigned: vec![false, false],
                attacks_cancelled: vec![false, false],
                origin: CombatEnemyOrigin::EncounterOnly { token_id: None },
            },
            CombatEnemy {
                instance_id: CombatInstanceId::from("e_leader"),
                enemy_id: EnemyId::from(leader_id),
                is_blocked: false,
                is_defeated: false,
                damage_assigned: false,
                is_required_for_conquest: false,
                summoned_by_instance_id: None,
                is_summoner_hidden: false,
                attacks_blocked: vec![false, false, false],
                attacks_damage_assigned: vec![false, false, false],
                attacks_cancelled: vec![false, false, false],
                origin: CombatEnemyOrigin::FactionLeader {
                    faction: Faction::Elementalist,
                    level: 5,
                    hex_coord: None,
                },
            },
        ],
        ..Default::default()
    }));

    let (obs, idx_map) = encode_state_v2(&state, 0);
    assert_all_finite_and_bounded(&obs);

    // u_thugs is allowed in Maze, u_bonds is NOT (Maze overrides Bonds of Loyalty!)
    let thugs = &obs.entities[idx_map.unit_by_instance_id["u_thugs"]];
    let bonds = &obs.entities[idx_map.unit_by_instance_id["u_bonds"]];
    assert_eq!(thugs.scalars[47], 1.0, "chosen Maze unit allowed");
    assert_eq!(bonds.scalars[47], 0.0, "non-chosen Bonds unit blocked in Maze");
    assert_eq!(thugs.scalars[34], 1.0, "poisoned wound_count == 2 / 2.0");

    // Orc Skirmishers has 2 attacks, first blocked, second awaiting assignment (damage 1)
    let skirm = &obs.entities[idx_map.combat_enemy_by_instance_id["e_skirm"]];
    assert!((skirm.scalars[4] - 2.0 / 4.0).abs() < 1e-6);
    assert!((skirm.scalars[5] - 1.0 / 20.0).abs() < 1e-6);

    // Faction leader level 5 + ArcaneImmunity bit (index 18 + 14 = 32)
    let leader = &obs.entities[idx_map.combat_enemy_by_instance_id["e_leader"]];
    assert_eq!(leader.scalars[43], 1.0, "is_faction_leader");
    assert!((leader.scalars[44] - 5.0 / 12.0).abs() < 1e-6, "leader_level 5");
    assert_eq!(leader.scalars[18 + 14], 1.0, "ArcaneImmunity ability bit");

    // Mismatched enemy color (e.g. Red Dragon token on OrcMarauder rampage hex) still marks is_rampaging
    let ramp_coord = HexCoord::new(1, -1);
    if let Some(hex) = state.map.hexes.get_mut(&ramp_coord.key()) {
        hex.rampaging_enemies.clear();
        hex.rampaging_enemies.push(RampagingEnemyType::OrcMarauder);
        hex.enemies.clear();
        hex.enemies.push(HexEnemy {
            token_id: EnemyTokenId::from(format_enemy_token_id(ENEMY_PROWLERS, 1)),
            color: EnemyColor::Red,
            is_revealed: false,
        });
    }
    let (mismatch_obs, mismatch_map) = encode_state_v2(&state, 0);
    let ramp_hex_idx = mismatch_map.hex_by_coord[&ramp_coord];
    assert_eq!(
        mismatch_obs.entities[ramp_hex_idx].scalars[42], 1.0,
        "mismatched enemy color on rampage hex must still set is_rampaging"
    );
}

#[test]
fn v2_dual_color_cards_encode_multi_hot_powered_by_without_dim_change() {
    use super::static_stats::{
        write_card_compact_stats, write_card_zone_stats, write_offer_card_static_stats,
        CARD_COMPACT_STATIC_DIM, CARD_FULL_STATIC_DIM, OFFER_CARD_STATIC_DIM,
    };
    use mk_data::cards::{
        CARD_CHILLING_STARE, CARD_EXPLOSIVE_BOLT, CARD_POWER_OF_CRYSTALS, CARD_RUSH_OF_ADRENALINE,
    };

    assert_eq!(CARD_FULL_STATIC_DIM, 59);
    assert_eq!(CARD_COMPACT_STATIC_DIM, 53);
    assert_eq!(OFFER_CARD_STATIC_DIM, 47);

    // Slot order in write_card_color and write_powered_by: [Red, Blue, Green, White, ...].
    let expected: &[(&str, [f32; 6])] = &[
        (CARD_POWER_OF_CRYSTALS, [0.0, 1.0, 1.0, 0.0, 0.0, 0.0]), // Green + Blue
        (CARD_EXPLOSIVE_BOLT, [1.0, 0.0, 0.0, 1.0, 0.0, 0.0]),    // White + Red
        (CARD_RUSH_OF_ADRENALINE, [1.0, 0.0, 1.0, 0.0, 0.0, 0.0]), // Red + Green
        (CARD_CHILLING_STARE, [0.0, 1.0, 0.0, 1.0, 0.0, 0.0]),    // Blue + White
    ];

    for &(card_id, want) in expected {
        let mut zone_buf = [0.0f32; CARD_FULL_STATIC_DIM];
        write_card_zone_stats(&mut zone_buf, card_id);
        assert_eq!(&zone_buf[5..11], want, "multi-hot zone color mismatch for {card_id}");
        assert_eq!(&zone_buf[11..17], want, "multi-hot powered_by mismatch for {card_id}");

        let mut compact_buf = [0.0f32; CARD_COMPACT_STATIC_DIM];
        write_card_compact_stats(&mut compact_buf, card_id);
        assert_eq!(&compact_buf[5..11], want, "multi-hot compact color mismatch for {card_id}");

        let mut offer_buf = [0.0f32; OFFER_CARD_STATIC_DIM];
        write_offer_card_static_stats(&mut offer_buf, card_id);
        assert_eq!(&offer_buf[0..6], want, "multi-hot offer color mismatch for {card_id}");
    }
}

#[test]
fn compute_dummy_turn_bounds_treats_dual_color_card_unsafe_if_either_color_has_crystal() {
    use crate::state_encoder::{compute_dummy_turn_bounds, count_safe_dummy_cards};
    use mk_data::cards::{CARD_MARCH, CARD_POWER_OF_CRYSTALS, CARD_RAGE};
    use mk_types::enums::{BasicManaColor, Hero};
    use mk_types::ids::CardId;

    let mut state = mk_engine::setup::create_solo_game(42, Hero::Arythea);
    let dummy = state.dummy_player.as_mut().unwrap();
    // Power of Crystals (Green primary / Blue secondary), March (Green), Rage (Red).
    dummy.deck = vec![
        CardId::from(CARD_POWER_OF_CRYSTALS),
        CardId::from(CARD_MARCH),
        CardId::from(CARD_RAGE),
    ];
    // [Red, Blue, Green, White]: only Blue crystal (secondary color of Power of Crystals).
    // March and Rage are safe; Power of Crystals is NOT safe.
    assert_eq!(count_safe_dummy_cards(dummy, &[0, 1, 0, 0]), 2);
    // Only Green crystal (primary color): Power of Crystals and March are unsafe; only Rage is safe.
    assert_eq!(count_safe_dummy_cards(dummy, &[0, 0, 1, 0]), 1);
    // No crystals: all 3 cards are safe.
    assert_eq!(count_safe_dummy_cards(dummy, &[0, 0, 0, 0]), 3);

    // 6 cards with Power of Crystals at position 3, 1 Green + 2 Blue crystals:
    // Dummy sums both colors (1 + 2 = 3 bonus flips) and finishes in 1 turn,
    // so compute_dummy_turn_bounds must report min_turns == 1 (never 2).
    dummy.crystals.clear();
    dummy.crystals.insert(BasicManaColor::Green, 1);
    dummy.crystals.insert(BasicManaColor::Blue, 2);
    dummy.deck = vec![
        CardId::from(CARD_MARCH),
        CardId::from(CARD_RAGE),
        CardId::from(CARD_POWER_OF_CRYSTALS),
        CardId::from(CARD_MARCH),
        CardId::from(CARD_RAGE),
        CardId::from(CARD_MARCH),
    ];
    let actual_turns = mk_engine::dummy_player::precompute_dummy_turns(dummy).len() as u32;
    assert_eq!(actual_turns, 1);
    let (min_turns, max_turns) = compute_dummy_turn_bounds(dummy);
    assert_eq!(min_turns, 1);
    assert!(min_turns <= actual_turns && actual_turns <= max_turns);
}

#[test]
fn v1_and_v2_agree_on_attack_phase_ranged_siege_and_unfortified_add_siege() {
    use crate::state_encoder::encode_state;
    use mk_data::cards::CARD_SWIFTNESS;
    use mk_data::enemies::{ENEMY_CURSED_HAGS, ENEMY_MINOTAUR, ENEMY_PROWLERS};
    use mk_data::enemy_piles::format_enemy_token_id;
    use mk_engine::action_pipeline::apply_legal_action;
    use mk_engine::combat::{execute_enter_combat_entries, CombatEnemyEntry, EnterCombatOptions};
    use mk_engine::legal_actions::enumerate_legal_actions_with_undo;
    use mk_engine::undo::UndoStack;
    use mk_types::enums::{BasicManaColor, CombatPhase, Hero, ManaColor, RoundPhase};
    use mk_types::ids::{CardId, EnemyTokenId, ModifierId};
    use mk_types::legal_action::LegalAction;
    use mk_types::modifier::{
        ActiveModifier, ModifierDuration, ModifierEffect, ModifierScope, ModifierSource,
    };
    use mk_types::state::{ManaToken, ManaTokenSource};

    const MOD_ADD_SIEGE: &str = "test_add_siege_v2";

    // 1. Attack phase with Ranged 3 (Swiftness powered) vs Prowlers (3) and Minotaur (5).
    let mut atk = create_solo_game(42, Hero::Arythea);
    place_initial_tiles(&mut atk);
    atk.round_phase = RoundPhase::PlayerTurns;
    atk.source.dice.clear();
    atk.players[0].hand = vec![CardId::from(CARD_SWIFTNESS)];
    atk.players[0].pure_mana.push(ManaToken {
        color: ManaColor::White,
        source: ManaTokenSource::Effect,
        cannot_power_spells: false,
    });
    execute_enter_combat_entries(
        &mut atk,
        0,
        &[
            CombatEnemyEntry::encounter_only(
                EnemyTokenId::from(format_enemy_token_id(ENEMY_PROWLERS, 1)),
                false,
            ),
            CombatEnemyEntry::encounter_only(
                EnemyTokenId::from(format_enemy_token_id(ENEMY_MINOTAUR, 1)),
                false,
            ),
        ],
        false,
        None,
        EnterCombatOptions::default(),
    )
    .unwrap();
    atk.combat.as_mut().unwrap().phase = CombatPhase::Attack;
    let mut undo = UndoStack::new();
    let legal = enumerate_legal_actions_with_undo(&atk, 0, &undo);
    let play_swift = legal
        .actions
        .iter()
        .find(|a| {
            matches!(
                a,
                LegalAction::PlayCardPowered {
                    card_id,
                    mana_color: Some(BasicManaColor::White),
                    ..
                } if card_id.as_str() == CARD_SWIFTNESS
            )
        })
        .cloned()
        .unwrap();
    apply_legal_action(&mut atk, &mut undo, 0, &play_swift, legal.epoch).unwrap();

    let v1 = encode_state(&atk, 0);
    let (v2, map) = encode_state_v2(&atk, 0);
    for (raw_idx, expected_defeat, expected_prog) in [(0usize, 1.0f32, 1.0f32), (1, 0.0, 0.6)] {
        let vis = map.combat_enemy_by_raw_idx[raw_idx].unwrap();
        let e_v1 = &v1.combat_enemy_scalars[raw_idx];
        let e_v2 = &v2.entities[vis].scalars;
        assert_eq!(e_v2[47], e_v1[13]);
        assert_eq!(e_v2[48], e_v1[14]);
        assert_eq!(e_v2[49], e_v1[15]);
        assert!((e_v2[47] - 3.0 / 20.0).abs() < 1e-6);
        assert_eq!(e_v2[48], expected_defeat);
        assert!((e_v2[49] - expected_prog).abs() < 1e-6);
    }

    // 2. RangedSiege with AddSiegeToAttacks + Ranged 3 vs unfortified Cursed Hags (armor 5).
    let mut rs = create_solo_game(42, Hero::Arythea);
    place_initial_tiles(&mut rs);
    rs.round_phase = RoundPhase::PlayerTurns;
    rs.source.dice.clear();
    rs.players[0].hand = vec![CardId::from(CARD_SWIFTNESS)];
    rs.players[0].pure_mana.push(ManaToken {
        color: ManaColor::White,
        source: ManaTokenSource::Effect,
        cannot_power_spells: false,
    });
    let pid = rs.players[0].id.clone();
    rs.active_modifiers.push(ActiveModifier {
        id: ModifierId::from(MOD_ADD_SIEGE),
        source: ModifierSource::Card {
            card_id: CardId::from(CARD_SWIFTNESS),
            player_id: pid.clone(),
        },
        duration: ModifierDuration::Combat,
        scope: ModifierScope::SelfScope,
        effect: ModifierEffect::AddSiegeToAttacks,
        created_at_round: 1,
        created_by_player_id: pid,
    });
    execute_enter_combat_entries(
        &mut rs,
        0,
        &[CombatEnemyEntry::encounter_only(
            EnemyTokenId::from(format_enemy_token_id(ENEMY_CURSED_HAGS, 1)),
            false,
        )],
        false,
        None,
        EnterCombatOptions::default(),
    )
    .unwrap();
    let mut rs_undo = UndoStack::new();
    let legal = enumerate_legal_actions_with_undo(&rs, 0, &rs_undo);
    let play_swift = legal
        .actions
        .iter()
        .find(|a| {
            matches!(
                a,
                LegalAction::PlayCardPowered {
                    card_id,
                    mana_color: Some(BasicManaColor::White),
                    ..
                } if card_id.as_str() == CARD_SWIFTNESS
            )
        })
        .cloned()
        .unwrap();
    apply_legal_action(&mut rs, &mut rs_undo, 0, &play_swift, legal.epoch).unwrap();

    let v1 = encode_state(&rs, 0);
    let (v2, map) = encode_state_v2(&rs, 0);
    let vis = map.combat_enemy_by_raw_idx[0].unwrap();
    assert_eq!(v2.entities[vis].scalars[47], v1.combat_enemy_scalars[0][13]);
    assert_eq!(v2.entities[vis].scalars[48], v1.combat_enemy_scalars[0][14]);
    assert_eq!(v2.entities[vis].scalars[49], v1.combat_enemy_scalars[0][15]);
    assert!((v2.entities[vis].scalars[47] - 3.0 / 20.0).abs() < 1e-6);
    assert_eq!(v2.entities[vis].scalars[48], 0.0);
    assert!((v2.entities[vis].scalars[49] - 0.6).abs() < 1e-6);
}

#[test]
fn pooled_healing_and_site_healing_emit_distinct_v1_and_v2_tokens() {
    use mk_data::units::UNIT_PEASANTS;
    use mk_types::state::PlayerFlags;

    let mut state = create_solo_game(31, Hero::Tovak);
    place_initial_tiles(&mut state);
    state.phase = mk_types::enums::GamePhase::Round;
    state.round_phase = RoundPhase::PlayerTurns;
    state.players[0].selected_tactic = Some(TacticId::from(TACTIC_EARLY_BIRD));
    let pos = HexCoord::new(0, 0);
    state.players[0].position = Some(pos);
    state.map.hexes.entry(pos.key()).and_modify(|h| {
        h.site = Some(Site {
            site_type: SiteType::Village,
            owner: None,
            is_conquered: false,
            is_burned: false,
            is_secret: false,
            city_color: None,
            mine_color: None,
            deep_mine_colors: None,
        });
    });
    state.players[0].flags.insert(PlayerFlags::IS_INTERACTING);
    state.players[0].flags.insert(PlayerFlags::REPUTATION_BONUS_APPLIED_THIS_TURN);
    state.players[0].influence_points = 3;
    state.players[0].healing_points = 1;
    state.players[0].hand = vec![CardId::from(CARD_WOUND), CardId::from(CARD_MARCH)];
    state.players[0].units.push(PlayerUnit {
        instance_id: UnitInstanceId::from("u_peasant"),
        unit_id: UnitId::from(UNIT_PEASANTS),
        level: 1,
        state: UnitState::Ready,
        wounded: true,
        poisoned: false,
        used_resistance_this_combat: false,
        used_ability_indices: vec![],
        mana_token: None,
    });

    let actions = enumerate_legal_actions(&state, 0).actions;
    let hero_idx = actions
        .iter()
        .position(|a| matches!(a, LegalAction::SpendHealingOnHero))
        .expect("SpendHealingOnHero must be legal");
    let unit_idx = actions
        .iter()
        .position(|a| matches!(a, LegalAction::SpendHealingOnUnit { .. }))
        .expect("SpendHealingOnUnit must be legal");
    let site_idx = actions
        .iter()
        .position(|a| matches!(a, LegalAction::InteractSite { healing: 1 }))
        .expect("InteractSite { healing: 1 } must be legal");

    let v1 = crate::action_encoder::encode_actions(&state, 0, &actions);
    let (_, index_map) = encode_state_v2(&state, 0);
    let v2 = encode_actions_v2(&state, 0, &actions, &index_map);

    let expected_action_ids = [
        (hero_idx, crate::vocab::ACTION_SPEND_HEALING_ON_HERO, crate::vocab::SOURCE_NORMAL_HEALING_POOL_HERO),
        (unit_idx, crate::vocab::ACTION_SPEND_HEALING_ON_UNIT, crate::vocab::SOURCE_NORMAL_HEALING_POOL_UNIT),
        (site_idx, "INTERACT", "normal.site.interact"),
    ];
    for (idx, expected_action, expected_source) in expected_action_ids {
        let a_id = crate::vocab::ACTION_TYPE_VOCAB.encode(expected_action);
        let s_id = crate::vocab::SOURCE_VOCAB.encode(expected_source);
        assert!(a_id > 0 && s_id > 0);
        assert_eq!(v1[idx].action_type_id, a_id);
        assert_eq!(v1[idx].source_id, s_id);
        assert_eq!(v2.action_ids[idx][0], a_id);
        assert_eq!(v2.action_ids[idx][1], s_id);
    }

    // All three action_type IDs and source IDs are pairwise distinct.
    let action_types: BTreeSet<u16> = [hero_idx, unit_idx, site_idx]
        .into_iter()
        .map(|i| v2.action_ids[i][0])
        .collect();
    let sources: BTreeSet<u16> = [hero_idx, unit_idx, site_idx]
        .into_iter()
        .map(|i| v2.action_ids[i][1])
        .collect();
    assert_eq!(action_types.len(), 3);
    assert_eq!(sources.len(), 3);

    // v2 entity pointers: none for SpendHealingOnHero, unit for SpendHealingOnUnit, hex for InteractSite.
    assert_eq!(v2.target_entity_idx[hero_idx], -1);
    assert_eq!(v2.secondary_entity_idx[hero_idx], -1);
    assert_eq!(
        v2.target_entity_idx[unit_idx] as usize,
        index_map.unit_by_instance_id["u_peasant"]
    );
    assert_eq!(
        v2.target_entity_idx[site_idx] as usize,
        index_map.hex_by_coord[&pos]
    );
}

#[test]
fn redact_hidden_info_borrows_without_clone_for_unrevealed_non_rampaging_hex_tokens() {
    use std::borrow::Cow;

    use mk_data::enemies::ENEMY_GUARDSMEN;
    use mk_data::scenarios::SCENARIO_FIRST_RECONNAISSANCE;
    use mk_engine::setup::create_solo_game_with_scenario;
    use mk_types::enums::RampagingEnemyType;
    use mk_types::ids::EnemyTokenId;
    use mk_types::state::{HexEnemy, RuinsToken};

    use super::state_encoder::redact_hidden_info_for_viewer;

    let mut state = create_solo_game_with_scenario(
        7,
        Hero::Arythea,
        get_scenario(SCENARIO_FIRST_RECONNAISSANCE).unwrap(),
        SCENARIO_FIRST_RECONNAISSANCE,
    );
    place_initial_tiles(&mut state);

    // Place an unconquered AncientRuins site with both an unrevealed enemy and unrevealed ruins
    // token on a passable hex adjacent to the player in PlayerTurns (so Move action encoding is
    // actually exercised alongside site/entity encoding).
    state.round_phase = RoundPhase::PlayerTurns;
    state.turn_order = vec![state.players[0].id.clone()];
    let player_pos = state.players[0].position.expect("player must have position");
    state.players[0].move_points = 10;
    let (target_key, target_coord) = state
        .map
        .hexes
        .iter()
        .find(|(_, h)| h.rampaging_enemies.is_empty() && h.coord.distance(player_pos) == 1)
        .map(|(k, h)| (k.clone(), h.coord))
        .expect("map must contain an adjacent non-rampaging hex");
    {
        let hex = state.map.hexes.get_mut(&target_key).unwrap();
        hex.terrain = Terrain::Plains;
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
        hex.enemies.push(HexEnemy {
            token_id: EnemyTokenId::from(format_enemy_token_id(ENEMY_GUARDSMEN, 0)),
            color: EnemyColor::Gray,
            is_revealed: false,
        });
        hex.ruins_token = Some(RuinsToken {
            token_id: sample_altar_ruins_id(),
            is_revealed: false,
        });
    }

    assert!(
        matches!(redact_hidden_info_for_viewer(&state, 0), Cow::Borrowed(_)),
        "unrevealed non-rampaging enemies and ruins tokens must not trigger full GameState::clone()"
    );

    // Verify encode_step_v2 is bit-identical when unrevealed non-rampaging enemy & ruins tokens
    // are swapped to completely different concrete tokens (guarding against any future unguarded
    // encoder read leaking hidden info without a redaction clone).
    let actions = enumerate_legal_actions(&state, 0);
    assert!(
        actions
            .actions
            .iter()
            .any(|a| matches!(a, LegalAction::Move { target, .. } if *target == target_coord)),
        "test fixture must exercise Move action encoding onto the modified hex"
    );
    let enc_before = encode_step_v2(&state, 0, &actions.actions);
    {
        let hex = state.map.hexes.get_mut(&target_key).unwrap();
        hex.enemies[0].token_id = EnemyTokenId::from(format_enemy_token_id(ENEMY_PROWLERS, 1));
        hex.ruins_token = Some(RuinsToken {
            token_id: sample_enemy_ruins_id(),
            is_revealed: false,
        });
    }
    assert!(matches!(
        redact_hidden_info_for_viewer(&state, 0),
        Cow::Borrowed(_)
    ));
    let enc_after = encode_step_v2(&state, 0, &actions.actions);
    assert_eq!(
        enc_before, enc_after,
        "swapping unrevealed non-rampaging enemy/ruins tokens must produce bit-identical encodings"
    );

    // Adding an unrevealed enemy to a rampaging hex MUST trigger redaction (Cow::Owned).
    let hex = state.map.hexes.get_mut(&target_key).unwrap();
    hex.rampaging_enemies.push(RampagingEnemyType::OrcMarauder);
    assert!(
        matches!(redact_hidden_info_for_viewer(&state, 0), Cow::Owned(_)),
        "unrevealed rampaging enemies must still trigger redaction clone"
    );
}

#[test]
fn borrowed_and_owned_entity_index_maps_produce_identical_step_encodings() {
    use crate::CARD_VOCAB;
    use mk_data::cards::{CARD_MARCH, CARD_RAGE, CARD_STAMINA, CARD_SWIFTNESS, CARD_WOUND};
    use mk_data::scenarios::SCENARIO_FIRST_RECONNAISSANCE;
    use mk_engine::setup::create_solo_game_with_scenario;
    use mk_types::ids::CardId;

    let mut state = create_solo_game_with_scenario(
        19,
        Hero::Arythea,
        get_scenario(SCENARIO_FIRST_RECONNAISSANCE).unwrap(),
        SCENARIO_FIRST_RECONNAISSANCE,
    );
    place_initial_tiles(&mut state);
    state.round_phase = RoundPhase::PlayerTurns;
    state.turn_order = vec![state.players[0].id.clone()];
    state.players[0].move_points = 6;
    // Populate deck and discard in deliberately non-canonical order with duplicates so
    // the independent oracle below catches any pile-ordering or deduplication regression.
    state.players[0].deck = vec![
        CardId::from(CARD_WOUND),
        CardId::from(CARD_MARCH),
        CardId::from(CARD_SWIFTNESS),
        CardId::from(CARD_MARCH),
        CardId::from(CARD_RAGE),
    ];
    state.players[0].discard = vec![
        CardId::from(CARD_STAMINA),
        CardId::from(CARD_WOUND),
        CardId::from(CARD_STAMINA),
    ];

    let actions = enumerate_legal_actions(&state, 0);
    // Hot path: uses BorrowedEntityIndexMap<'_>
    let fast_step = encode_step_v2(&state, 0, &actions.actions);
    // Public API path: converts to owned EntityIndexMap
    let (owned_state, owned_map) = encode_state_v2(&state, 0);
    let owned_actions = encode_actions_v2(&state, 0, &actions.actions, &owned_map);

    assert_eq!(fast_step.state, owned_state);
    assert_eq!(fast_step.actions, owned_actions);

    // Independent oracle for canonical pile token order: sorted ascending by
    // (CARD_VOCAB.encode(card_id), card_id) with deduplicated counts scaled by 1/20.
    let expected_pile = |cards: &[(&str, u32)]| -> Vec<(u16, f32)> {
        let mut entries: Vec<(u16, &str, u32)> = cards
            .iter()
            .map(|&(cid, count)| (CARD_VOCAB.encode(cid), cid, count))
            .collect();
        entries.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(b.1)));
        entries
            .into_iter()
            .map(|(vid, _, count)| (vid, (count as f32 / 20.0).min(1.0)))
            .collect()
    };
    let actual_deck: Vec<(u16, f32)> = fast_step
        .state
        .entities
        .iter()
        .filter(|e| e.entity_type == EntityType::DeckCard)
        .map(|e| (e.vocab_ids[0], e.scalars[59]))
        .collect();
    let actual_discard: Vec<(u16, f32)> = fast_step
        .state
        .entities
        .iter()
        .filter(|e| e.entity_type == EntityType::DiscardCard)
        .map(|e| (e.vocab_ids[0], e.scalars[59]))
        .collect();
    assert_eq!(
        actual_deck,
        expected_pile(&[
            (CARD_MARCH, 2),
            (CARD_RAGE, 1),
            (CARD_SWIFTNESS, 1),
            (CARD_WOUND, 1),
        ]),
        "deck pile tokens must preserve canonical (vocab_id, card_id) order and counts"
    );
    assert_eq!(
        actual_discard,
        expected_pile(&[(CARD_STAMINA, 2), (CARD_WOUND, 1)]),
        "discard pile tokens must preserve canonical (vocab_id, card_id) order and counts"
    );
}

#[test]
fn v2_unit_entity_encodes_effective_mysterious_box_banner_id() {
    use crate::CARD_VOCAB;
    use mk_data::cards::{CARD_BANNER_OF_GLORY, CARD_MYSTERIOUS_BOX};
    use mk_data::units::UNIT_PEASANTS;
    use mk_types::state::{MysteriousBoxState, MysteriousBoxUsage};

    let mut state = create_solo_game(42, Hero::Arythea);
    state.round_phase = RoundPhase::PlayerTurns;
    let unit_iid = UnitInstanceId::from("unit_box_banner");
    state.players[0].units.push(PlayerUnit {
        instance_id: unit_iid.clone(),
        unit_id: UnitId::from(UNIT_PEASANTS),
        level: 1,
        state: UnitState::Ready,
        wounded: false,
        poisoned: false,
        used_resistance_this_combat: false,
        used_ability_indices: Vec::new(),
        mana_token: None,
    });
    state.players[0].play_area.push(CardId::from(CARD_MYSTERIOUS_BOX));
    state.players[0].mysterious_box_state = Some(MysteriousBoxState {
        revealed_artifact_id: CardId::from(CARD_BANNER_OF_GLORY),
        used_as: MysteriousBoxUsage::Banner,
        played_card_from_hand_before_play: false,
    });
    state.players[0].attached_banners.push(BannerAttachment {
        banner_id: CardId::from(CARD_MYSTERIOUS_BOX),
        unit_instance_id: unit_iid,
        is_used_this_round: false,
    });

    let (encoded, _) = encode_state_v2(&state, 0);
    let unit_entity = encoded
        .entities
        .iter()
        .find(|e| e.entity_type == EntityType::Unit)
        .expect("unit entity emitted");
    assert_eq!(
        unit_entity.vocab_ids[1],
        CARD_VOCAB.encode(CARD_BANNER_OF_GLORY),
        "Mysterious Box temporary banner must encode revealed Banner vocab ID, not mysterious_box"
    );
}

