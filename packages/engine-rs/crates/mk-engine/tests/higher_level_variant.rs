//! Integration tests for #546 Variant: Starting at a Higher Level (Shades of Tezla).

use mk_data::levels::LEVEL_THRESHOLDS;
use mk_data::scenarios::{
    apply_higher_level_variant, dungeon_lords_2p, first_reconnaissance, full_conquest_4p,
    lost_relic_competitive_2p, solo_conquest, SCENARIO_DUNGEON_LORDS_2P,
    SCENARIO_FULL_CONQUEST_4P, SCENARIO_LOST_RELIC_COMPETITIVE_2P,
    SCENARIO_SOLO_CONQUEST,
};
use mk_engine::action_pipeline::apply_legal_action;
use mk_engine::client_state::{to_client_state, PENDING_KIND_HIGHER_LEVEL_DRAFT};
use mk_engine::higher_level_draft::{
    AA_INFLUENCE_COST, ARTIFACT_INFLUENCE_COST, CRYSTAL_INFLUENCE_COST,
    SPELL_CRYSTAL_INFLUENCE_COST, SPELL_INFLUENCE_COST,
};
use mk_engine::legal_actions::{enumerate_legal_actions, interactive_player_id};
use mk_engine::setup::{
    create_multiplayer_game, create_solo_game_with_scenario, place_initial_tiles,
};
use mk_engine::undo::UndoStack;
use mk_types::enums::{BasicManaColor, Hero, RoundPhase};
use mk_types::events::GameEvent;
use mk_types::legal_action::{HigherLevelDraftAction, LegalAction};
use mk_types::pending::{ActivePending, LevelUpRewardPhase, PendingHigherLevelDraft};
use mk_types::state::{
    GameState, DEFAULT_HIGHER_LEVEL_INFLUENCE_PER_LEVEL, MAX_HIGHER_LEVEL_INFLUENCE_PER_LEVEL,
};

fn apply(state: &mut GameState, undo: &mut UndoStack, player_idx: usize, action: &LegalAction) {
    let epoch = state.action_epoch;
    apply_legal_action(state, undo, player_idx, action, epoch).unwrap();
}

fn draft_of(state: &GameState, player_idx: usize) -> &PendingHigherLevelDraft {
    match state.players[player_idx].pending.active.as_ref() {
        Some(ActivePending::HigherLevelDraft(d)) => d,
        other => panic!("expected HigherLevelDraft for player {player_idx}, got {other:?}"),
    }
}

fn pick_all_drawn_skills(state: &mut GameState, undo: &mut UndoStack, player_idx: usize) -> usize {
    let mut picked = 0;
    while matches!(
        state.players[player_idx].pending.active,
        Some(ActivePending::LevelUpReward(ref r)) if r.phase == LevelUpRewardPhase::SelectSkill
    ) {
        let actions = enumerate_legal_actions(state, player_idx).actions;
        let pick = actions
            .into_iter()
            .find(|a| matches!(a, LegalAction::ChooseLevelUpSkill { from_common_pool: false, .. }))
            .expect("expected drawn skill pick");
        apply(state, undo, player_idx, &pick);
        picked += 1;
    }
    picked
}

#[test]
fn apply_higher_level_variant_validates_bounds_and_sets_flags() {
    let mut cfg = first_reconnaissance();
    assert!(!cfg.skills_enabled);
    assert!(!cfg.higher_level_draft);
    assert_eq!(cfg.higher_level_influence_per_level, DEFAULT_HIGHER_LEVEL_INFLUENCE_PER_LEVEL);

    assert!(apply_higher_level_variant(&mut cfg, 1, None).is_err());
    assert!(apply_higher_level_variant(&mut cfg, 11, None).is_err());
    assert!(apply_higher_level_variant(&mut cfg, 3, Some(MAX_HIGHER_LEVEL_INFLUENCE_PER_LEVEL + 1)).is_err());

    apply_higher_level_variant(&mut cfg, 3, None).unwrap();
    assert_eq!(cfg.starting_level, 3);
    assert_eq!(cfg.starting_fame, LEVEL_THRESHOLDS[2]);
    assert!(cfg.higher_level_draft);
    assert!(cfg.skills_enabled);
    assert_eq!(cfg.higher_level_influence_per_level, DEFAULT_HIGHER_LEVEL_INFLUENCE_PER_LEVEL);

    // Zero influence per level is valid.
    apply_higher_level_variant(&mut cfg, 2, Some(0)).unwrap();
    assert_eq!(cfg.higher_level_influence_per_level, 0);

    // Lost Relic defaults to 9 Fame (Level 3): choosing Level 3 preserves 9,
    // while choosing Level 2 normalizes Fame down to Level 2's threshold.
    let mut relic_l3 = lost_relic_competitive_2p();
    assert_eq!(relic_l3.starting_fame, 9);
    apply_higher_level_variant(&mut relic_l3, 3, None).unwrap();
    assert_eq!(relic_l3.starting_fame, 9);
    assert_eq!(relic_l3.starting_level, 3);

    let mut relic_l2 = lost_relic_competitive_2p();
    apply_higher_level_variant(&mut relic_l2, 2, None).unwrap();
    assert_eq!(relic_l2.starting_level, 2);
    assert_eq!(relic_l2.starting_fame, LEVEL_THRESHOLDS[1]);
    assert_eq!(mk_data::levels::get_level_from_fame(relic_l2.starting_fame as i32), 2);
}

#[test]
fn bonds_of_loyalty_grants_extra_draft_command_slot_and_binds_overflow_unit() {
    let mut cfg = solo_conquest();
    apply_higher_level_variant(&mut cfg, 2, None).unwrap();
    let mut state = create_solo_game_with_scenario(42, Hero::Norowas, cfg, SCENARIO_SOLO_CONQUEST);
    place_initial_tiles(&mut state);
    let mut undo = UndoStack::new();

    pick_all_drawn_skills(&mut state, &mut undo, 0);
    // Replace picked skill with Bonds of Loyalty to exercise the extra command slot deterministically.
    state.players[0].skills = vec![mk_types::ids::SkillId::from(
        mk_data::skills::SKILL_NOROWAS_BONDS_OF_LOYALTY,
    )];
    if let Some(ActivePending::HigherLevelDraft(ref mut d)) = state.players[0].pending.active {
        d.drawn_units = vec![
            mk_types::ids::UnitId::from(mk_data::units::UNIT_PEASANTS),
            mk_types::ids::UnitId::from(mk_data::units::UNIT_PEASANTS),
        ];
    }

    assert_eq!(state.players[0].command_tokens, 1);
    assert!(state.players[0].bonds_of_loyalty_unit_instance_id.is_none());

    apply(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ResolveHigherLevelDraft {
            action: HigherLevelDraftAction::BuyUnit {
                index: 0,
                mana_color: None,
            },
        },
    );
    assert_eq!(state.players[0].units.len(), 1);
    assert!(state.players[0].bonds_of_loyalty_unit_instance_id.is_none());

    // Second unit must still be enumerated and bind to the Bonds of Loyalty slot.
    let actions = enumerate_legal_actions(&state, 0).actions;
    assert!(actions.contains(&LegalAction::ResolveHigherLevelDraft {
        action: HigherLevelDraftAction::BuyUnit {
            index: 0,
            mana_color: None,
        },
    }));
    apply(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ResolveHigherLevelDraft {
            action: HigherLevelDraftAction::BuyUnit {
                index: 0,
                mana_color: None,
            },
        },
    );
    assert_eq!(state.players[0].units.len(), 2);
    assert_eq!(
        state.players[0].bonds_of_loyalty_unit_instance_id.as_ref(),
        Some(&state.players[0].units[1].instance_id)
    );
}

#[test]
fn level_2_has_command_cap_1_and_zero_free_aas() {
    let mut cfg = solo_conquest();
    apply_higher_level_variant(&mut cfg, 2, None).unwrap();
    let mut state = create_solo_game_with_scenario(42, Hero::Arythea, cfg, SCENARIO_SOLO_CONQUEST);
    place_initial_tiles(&mut state);
    let mut undo = UndoStack::new();

    let picked = pick_all_drawn_skills(&mut state, &mut undo, 0);
    assert_eq!(picked, 1);
    assert_eq!(state.players[0].command_tokens, 1);

    let draft = draft_of(&state, 0);
    assert_eq!(draft.starting_level, 2);
    assert_eq!(draft.drawn_aas.len(), 4);
    assert_eq!(draft.drawn_units.len(), 3);
    assert_eq!(draft.drawn_spells.len(), 2);
    assert_eq!(draft.drawn_artifacts.len(), 1);
    assert_eq!(draft.free_aas_remaining, 0);
    assert_eq!(draft.influence_remaining, 12);

    // Finish is immediately legal with 0 free AAs.
    let actions = enumerate_legal_actions(&state, 0).actions;
    assert!(actions.contains(&LegalAction::ResolveHigherLevelDraft {
        action: HigherLevelDraftAction::Finish,
    }));

    // Buy a cheap unit and verify command cap blocks buying a second unit.
    let buy_unit_action = actions
        .iter()
        .find(|a| {
            matches!(
                a,
                LegalAction::ResolveHigherLevelDraft {
                    action: HigherLevelDraftAction::BuyUnit { .. }
                }
            )
        })
        .expect("level 2 seed 42 should offer at least one affordable BuyUnit");
    apply(&mut state, &mut undo, 0, buy_unit_action);
    assert_eq!(state.players[0].units.len(), 1);
    let actions_after = enumerate_legal_actions(&state, 0).actions;
    assert!(
        !actions_after.iter().any(|a| matches!(
            a,
            LegalAction::ResolveHigherLevelDraft {
                action: HigherLevelDraftAction::BuyUnit { .. }
            }
        )),
        "command cap 1 should prevent recruiting a second unit"
    );
}

#[test]
fn level_3_rulebook_example_and_leftover_influence_gives_plus_1_fame_total() {
    let mut cfg = solo_conquest();
    apply_higher_level_variant(&mut cfg, 3, None).unwrap();
    let mut state = create_solo_game_with_scenario(7, Hero::Goldyx, cfg, SCENARIO_SOLO_CONQUEST);
    place_initial_tiles(&mut state);
    let mut undo = UndoStack::new();

    let initial_fame = state.players[0].fame;
    assert_eq!(initial_fame, LEVEL_THRESHOLDS[2] as i32);
    let initial_offer_aas = state.offers.advanced_actions.clone();
    let initial_aa_deck_len = state.decks.advanced_action_deck.len();
    let initial_unit_deck_len = state.decks.unit_deck.len();
    let initial_spell_deck_len = state.decks.spell_deck.len();

    let picked = pick_all_drawn_skills(&mut state, &mut undo, 0);
    assert_eq!(picked, 1);
    // Skill pick during higher_level_draft must NOT pull from the common AA offer.
    assert_eq!(state.offers.advanced_actions, initial_offer_aas);

    let draft = draft_of(&state, 0);
    assert_eq!(draft.drawn_aas.len(), 5);
    assert_eq!(draft.drawn_units.len(), 4);
    assert_eq!(draft.drawn_spells.len(), 3);
    assert_eq!(draft.drawn_artifacts.len(), 2);
    assert_eq!(draft.free_aas_remaining, 1);
    assert_eq!(draft.influence_remaining, 18);

    // Client state exposes owner-only higher_level_draft_data and kind.
    let client = to_client_state(&state, &state.players[0].id);
    let pending = client.players[0].pending.as_ref().unwrap();
    assert_eq!(pending.kind, PENDING_KIND_HIGHER_LEVEL_DRAFT);
    let draft_data = pending.higher_level_draft_data.as_ref().unwrap();
    assert_eq!(draft_data.drawn_unit_costs.len(), draft_data.drawn_units.len());
    for (uid, &cost) in draft_data.drawn_units.iter().zip(&draft_data.drawn_unit_costs) {
        assert_eq!(cost, mk_data::units::get_unit(uid.as_str()).unwrap().influence_cost);
    }
    assert!(client.higher_level_draft);

    // Finish is blocked while free AA remains.
    let actions = enumerate_legal_actions(&state, 0).actions;
    assert!(!actions.contains(&LegalAction::ResolveHigherLevelDraft {
        action: HigherLevelDraftAction::Finish,
    }));
    let epoch = state.action_epoch;
    let err = apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ResolveHigherLevelDraft {
            action: HigherLevelDraftAction::Finish,
        },
        epoch,
    );
    assert!(err.is_err());
    assert!(matches!(state.players[0].pending.active, Some(ActivePending::HigherLevelDraft(_))));

    // Claim the 1 free AA (emits CardGained and keeps 18 influence).
    let claimed_aa = draft_of(&state, 0).drawn_aas[0].clone();
    let epoch = state.action_epoch;
    let res = apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ResolveHigherLevelDraft {
            action: HigherLevelDraftAction::ClaimFreeAdvancedAction { index: 0 },
        },
        epoch,
    )
    .unwrap();
    assert!(res.events.iter().any(|e| matches!(e, GameEvent::CardGained { card_id, .. } if card_id == &claimed_aa)));
    assert_eq!(draft_of(&state, 0).free_aas_remaining, 0);
    assert_eq!(draft_of(&state, 0).influence_remaining, 18);

    // Finish with 18 leftover Influence -> MUST grant only +1 Fame total, NOT +2+.
    let pre_finish_deck_total =
        state.players[0].hand.len() + state.players[0].deck.len() + draft_of(&state, 0).purchased_cards.len();
    apply(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ResolveHigherLevelDraft {
            action: HigherLevelDraftAction::Finish,
        },
    );
    assert_eq!(state.players[0].fame, initial_fame + 1);
    assert!(state.players[0].pending.active.is_none());
    assert_eq!(state.players[0].hand.len() + state.players[0].deck.len(), pre_finish_deck_total);
    assert_eq!(state.players[0].hand.len(), state.players[0].hand_limit as usize);
    // Unpicked cards returned to their decks.
    assert_eq!(state.decks.advanced_action_deck.len(), initial_aa_deck_len - 1);
    assert_eq!(state.decks.unit_deck.len(), initial_unit_deck_len);
    assert_eq!(state.decks.spell_deck.len(), initial_spell_deck_len);
    assert_eq!(state.decks.artifact_deck.len(), mk_data::cards::ARTIFACT_IDS.len());
}

#[test]
fn level_5_custom_influence_grants_two_skill_picks_two_free_aas_and_hand_limit_6() {
    let mut cfg = solo_conquest();
    apply_higher_level_variant(&mut cfg, 5, Some(4)).unwrap();
    let mut state = create_solo_game_with_scenario(19, Hero::Tovak, cfg, SCENARIO_SOLO_CONQUEST);
    place_initial_tiles(&mut state);
    let mut undo = UndoStack::new();

    assert_eq!(state.players[0].hand_limit, 6);
    assert_eq!(state.players[0].hand.len(), 6);
    let picked = pick_all_drawn_skills(&mut state, &mut undo, 0);
    assert_eq!(picked, 2, "Level 5 must grant skill picks for levels 2 and 4");
    assert_eq!(state.players[0].skills.len(), 2);

    let draft = draft_of(&state, 0);
    assert_eq!(draft.free_aas_remaining, 2);
    assert_eq!(draft.influence_remaining, 20);
    assert_eq!(draft.drawn_aas.len(), 7);
    assert_eq!(draft.drawn_units.len(), 6);
    assert_eq!(draft.drawn_spells.len(), 5);
    assert_eq!(draft.drawn_artifacts.len(), 4);
}

#[test]
fn crystal_cap_3_spell_crystal_discount_and_undo_before_finish() {
    let mut cfg = solo_conquest();
    apply_higher_level_variant(&mut cfg, 4, Some(10)).unwrap();
    let mut state = create_solo_game_with_scenario(101, Hero::Arythea, cfg, SCENARIO_SOLO_CONQUEST);
    place_initial_tiles(&mut state);
    let mut undo = UndoStack::new();
    pick_all_drawn_skills(&mut state, &mut undo, 0);

    // Claim the 1 free AA first.
    apply(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ResolveHigherLevelDraft {
            action: HigherLevelDraftAction::ClaimFreeAdvancedAction { index: 0 },
        },
    );

    // Arythea starts higher-level with 2 Red crystals. Buy 1 Red crystal -> capped at 3.
    assert_eq!(state.players[0].crystals.red, 2);
    let inf_before_crystal = draft_of(&state, 0).influence_remaining;
    apply(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ResolveHigherLevelDraft {
            action: HigherLevelDraftAction::BuyCrystal {
                color: BasicManaColor::Red,
            },
        },
    );
    assert_eq!(state.players[0].crystals.red, 3);
    assert_eq!(draft_of(&state, 0).influence_remaining, inf_before_crystal - CRYSTAL_INFLUENCE_COST);

    // Red crystal buy is no longer legal and rejected on direct call.
    assert!(!enumerate_legal_actions(&state, 0).actions.contains(
        &LegalAction::ResolveHigherLevelDraft {
            action: HigherLevelDraftAction::BuyCrystal {
                color: BasicManaColor::Red,
            },
        }
    ));
    let epoch = state.action_epoch;
    assert!(apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ResolveHigherLevelDraft {
            action: HigherLevelDraftAction::BuyCrystal {
                color: BasicManaColor::Red,
            },
        },
        epoch,
    )
    .is_err());

    // Undo the crystal purchase cleanly!
    apply(&mut state, &mut undo, 0, &LegalAction::Undo);
    assert_eq!(state.players[0].crystals.red, 2);
    assert_eq!(draft_of(&state, 0).influence_remaining, inf_before_crystal);

    // Test spell crystal discount (7 + matching crystal) vs full price (9).
    // Inject a guaranteed red spell at index 0 for deterministic coverage.
    let red_spell = mk_data::cards::SPELL_IDS
        .iter()
        .copied()
        .find(|id| mk_data::cards::get_spell_color(id) == Some(BasicManaColor::Red))
        .unwrap();
    if let Some(ActivePending::HigherLevelDraft(ref mut d)) = state.players[0].pending.active {
        d.drawn_spells[0] = red_spell.into();
    }
    let inf_before_spell = draft_of(&state, 0).influence_remaining;
    let red_before = state.players[0].crystals.red;
    apply(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ResolveHigherLevelDraft {
            action: HigherLevelDraftAction::BuySpell {
                index: 0,
                use_crystal: true,
            },
        },
    );
    assert_eq!(state.players[0].crystals.red, red_before - 1);
    assert_eq!(
        draft_of(&state, 0).influence_remaining,
        inf_before_spell - SPELL_CRYSTAL_INFLUENCE_COST
    );

    // Verify paid AA (6), full spell (9), and artifact (12) prices.
    let inf_before_aa = draft_of(&state, 0).influence_remaining;
    apply(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ResolveHigherLevelDraft {
            action: HigherLevelDraftAction::BuyAdvancedAction { index: 0 },
        },
    );
    assert_eq!(draft_of(&state, 0).influence_remaining, inf_before_aa - AA_INFLUENCE_COST);

    let inf_before_full_spell = draft_of(&state, 0).influence_remaining;
    apply(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ResolveHigherLevelDraft {
            action: HigherLevelDraftAction::BuySpell {
                index: 0,
                use_crystal: false,
            },
        },
    );
    assert_eq!(
        draft_of(&state, 0).influence_remaining,
        inf_before_full_spell - SPELL_INFLUENCE_COST
    );

    let inf_before_art = draft_of(&state, 0).influence_remaining;
    apply(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ResolveHigherLevelDraft {
            action: HigherLevelDraftAction::BuyArtifact { index: 0 },
        },
    );
    assert_eq!(
        draft_of(&state, 0).influence_remaining,
        inf_before_art - ARTIFACT_INFLUENCE_COST
    );

    // Finish creates a checkpoint so undo cannot roll back past Finish.
    apply(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ResolveHigherLevelDraft {
            action: HigherLevelDraftAction::Finish,
        },
    );
    assert!(!undo.can_undo());
}

#[test]
fn four_player_sequential_handoff_and_common_skills_redaction() {
    let mut cfg = full_conquest_4p();
    apply_higher_level_variant(&mut cfg, 3, None).unwrap();
    let mut state = create_multiplayer_game(
        55,
        &[Hero::Arythea, Hero::Tovak, Hero::Goldyx, Hero::Norowas],
        cfg,
        SCENARIO_FULL_CONQUEST_4P,
    );
    place_initial_tiles(&mut state);
    let mut undo = UndoStack::new();

    for p_idx in 0..4 {
        assert_eq!(interactive_player_id(&state), Some(&state.players[p_idx].id));
        pick_all_drawn_skills(&mut state, &mut undo, p_idx);
        assert_eq!(interactive_player_id(&state), Some(&state.players[p_idx].id));

        // Other players must NOT see the owner's higher_level_draft_data.
        let other_idx = (p_idx + 1) % 4;
        let other_view = to_client_state(&state, &state.players[other_idx].id);
        assert!(other_view.players[p_idx].pending.as_ref().unwrap().higher_level_draft_data.is_none());

        // Each player leaves 1 unchosen drawn skill in common_skills.
        assert_eq!(state.offers.common_skills.len(), p_idx + 1);

        apply(
            &mut state,
            &mut undo,
            p_idx,
            &LegalAction::ResolveHigherLevelDraft {
                action: HigherLevelDraftAction::ClaimFreeAdvancedAction { index: 0 },
            },
        );
        apply(
            &mut state,
            &mut undo,
            p_idx,
            &LegalAction::ResolveHigherLevelDraft {
                action: HigherLevelDraftAction::Finish,
            },
        );
    }

    assert_eq!(state.round_phase, RoundPhase::TacticsSelection);
    assert!(state.players.iter().all(|p| p.pending.active.is_none()));
    assert_eq!(state.offers.common_skills.len(), 4);
}

#[test]
fn dungeon_lords_with_higher_level_start_preserves_both_secret_sites_and_draft() {
    let mut cfg = dungeon_lords_2p();
    apply_higher_level_variant(&mut cfg, 3, None).unwrap();
    let mut state = create_multiplayer_game(
        9,
        &[Hero::Arythea, Hero::Tovak],
        cfg,
        SCENARIO_DUNGEON_LORDS_2P,
    );
    place_initial_tiles(&mut state);
    let mut undo = UndoStack::new();

    // First resolve any setup secret-site placements without losing player 0's LevelUpReward.
    let mut secret_site_picks = 0;
    while let Some(p_idx) = state
        .players
        .iter()
        .position(|p| matches!(p.pending.active, Some(ActivePending::SelectSecretSiteHex(_))))
    {
        assert_eq!(interactive_player_id(&state), Some(&state.players[p_idx].id));
        let pick = enumerate_legal_actions(&state, p_idx)
            .actions
            .into_iter()
            .find(|a| matches!(a, LegalAction::SelectSecretSiteHex { .. }))
            .expect("expected SelectSecretSiteHex");
        apply(&mut state, &mut undo, p_idx, &pick);
        secret_site_picks += 1;
    }
    assert!(secret_site_picks > 0, "Dungeon Lords setup must place secret sites");

    // Once secret sites finish, both players must still get their LevelUpReward and HigherLevelDraft!
    for p_idx in 0..2 {
        assert_eq!(interactive_player_id(&state), Some(&state.players[p_idx].id));
        let picked = pick_all_drawn_skills(&mut state, &mut undo, p_idx);
        assert_eq!(picked, 1);
        apply(
            &mut state,
            &mut undo,
            p_idx,
            &LegalAction::ResolveHigherLevelDraft {
                action: HigherLevelDraftAction::ClaimFreeAdvancedAction { index: 0 },
            },
        );
        apply(
            &mut state,
            &mut undo,
            p_idx,
            &LegalAction::ResolveHigherLevelDraft {
                action: HigherLevelDraftAction::Finish,
            },
        );
    }
    assert!(state.players.iter().all(|p| p.pending.active.is_none()));
}

#[test]
fn lost_relic_quick_start_stays_preserved_without_draft() {
    let cfg = lost_relic_competitive_2p();
    assert!(!cfg.higher_level_draft);
    assert_eq!(cfg.starting_level, 3);
    let mut state = create_multiplayer_game(
        11,
        &[Hero::Arythea, Hero::Tovak],
        cfg,
        SCENARIO_LOST_RELIC_COMPETITIVE_2P,
    );
    place_initial_tiles(&mut state);
    let mut undo = UndoStack::new();

    // Player 0 picks from common pool -> Wait: on p0, drawn skill transitions to SelectAdvancedAction (NOT HigherLevelDraft).
    let p0_pick = enumerate_legal_actions(&state, 0)
        .actions
        .into_iter()
        .find(|a| matches!(a, LegalAction::ChooseLevelUpSkill { from_common_pool: false, .. }))
        .unwrap();
    apply(&mut state, &mut undo, 0, &p0_pick);
    assert!(matches!(
        state.players[0].pending.active,
        Some(ActivePending::LevelUpReward(ref r)) if r.phase == LevelUpRewardPhase::SelectAdvancedAction
    ));
}

#[test]
fn level_1_games_do_not_initialize_artifact_deck_or_touch_rng() {
    let cfg_a = solo_conquest();
    let cfg_b = solo_conquest();
    let mut state_a = create_solo_game_with_scenario(1234, Hero::Goldyx, cfg_a, SCENARIO_SOLO_CONQUEST);
    let mut state_b = create_solo_game_with_scenario(1234, Hero::Goldyx, cfg_b, SCENARIO_SOLO_CONQUEST);
    place_initial_tiles(&mut state_a);
    place_initial_tiles(&mut state_b);

    assert!(!state_a.decks.artifact_deck_initialized);
    assert!(state_a.decks.artifact_deck.is_empty());
    assert_eq!(state_a.rng, state_b.rng);
    let client = to_client_state(&state_a, &state_a.players[0].id);
    assert!(!client.higher_level_draft);
}
