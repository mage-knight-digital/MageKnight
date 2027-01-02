//! Behavioral regression tests for Blood of Ancients (Powered) combat offer filtering (#1928).

use mk_data::cards::{
    CARD_BLOOD_OF_ANCIENTS, CARD_BRAEVALAR_ONE_WITH_THE_LAND, CARD_FIRE_BOLT, CARD_ICE_SHIELD,
    CARD_MAXIMAL_EFFECT, CARD_POWER_OF_CRYSTALS, CARD_PURE_MAGIC, CARD_RAGE,
    CARD_REFRESHING_WALK, CARD_REGENERATION, CARD_RITUAL_ATTACK, CARD_TRAINING, CARD_WOUND,
};
use mk_data::enemies::{ENEMY_DIGGERS, ENEMY_ORC_STONETHROWERS};
use mk_data::enemy_piles::format_enemy_token_id;
use mk_data::scenarios::{first_reconnaissance, SCENARIO_FIRST_RECONNAISSANCE};
use mk_data::tactics::TACTIC_GREAT_START;
use mk_data::units::UNIT_PEASANTS;
use mk_engine::{
    action_pipeline::{apply_checked_action, apply_legal_action},
    client_state::to_client_state,
    combat::{execute_enter_combat, EnterCombatOptions},
    legal_actions::enumerate_legal_actions_with_undo,
    setup::{create_solo_game_with_scenario, create_two_player_game, place_initial_tiles},
    undo::UndoStack,
};
use mk_types::{
    effect::CardEffect,
    enums::{
        CombatPhase, Hero, ManaColor, PvpCombatPhase, PvpSubPhase, RoundPhase, Terrain, UnitState,
    },
    events::GameEvent,
    hex::HexCoord,
    ids::{CardId, EnemyTokenId, UnitId, UnitInstanceId},
    legal_action::LegalAction,
    pending::{ActivePending, ChoiceResolution, PendingChoice},
    scoring::ExpansionId,
    state::{GameState, ManaToken, ManaTokenSource, PlayerUnit, PvpCombatState},
};

const PEASANTS_INSTANCE_ID: &str = "unit_peasants_1";

fn apply_checked(state: &mut GameState, undo: &mut UndoStack, action: &LegalAction) -> Vec<GameEvent> {
    let epoch = state.action_epoch;
    apply_checked_action(state, undo, 0, action, epoch)
        .unwrap_or_else(|err| panic!("checked action {action:?} failed: {err:?}"))
        .events
}

fn apply_forced(
    state: &mut GameState,
    undo: &mut UndoStack,
    action: &LegalAction,
) -> Result<(), mk_engine::action_pipeline::ApplyError> {
    let epoch = state.action_epoch;
    apply_legal_action(state, undo, 0, action, epoch).map(|_| ())
}

fn legal_actions(state: &GameState, undo: &UndoStack) -> Vec<LegalAction> {
    enumerate_legal_actions_with_undo(state, 0, undo).actions
}

fn push_token(state: &mut GameState, color: ManaColor) {
    state.players[0].pure_mana.push(ManaToken {
        color,
        source: ManaTokenSource::Effect,
        cannot_power_spells: false,
    });
}

fn make_spent_peasants() -> PlayerUnit {
    PlayerUnit {
        instance_id: UnitInstanceId::from(PEASANTS_INSTANCE_ID),
        unit_id: UnitId::from(UNIT_PEASANTS),
        level: 1,
        state: UnitState::Spent,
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
    apply_checked(
        &mut state,
        &mut undo,
        &LegalAction::SelectTactic {
            tactic_id: TACTIC_GREAT_START.into(),
        },
    );
    (state, undo)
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
    while state.combat.as_ref().unwrap().phase != target_phase {
        let phase = state.combat.as_ref().unwrap().phase;
        if phase == CombatPhase::AssignDamage {
            if let Some(assign) = legal_actions(&state, &undo)
                .into_iter()
                .find(|a| matches!(a, LegalAction::AssignDamageToHero { .. }))
            {
                apply_checked(&mut state, &mut undo, &assign);
            } else {
                apply_checked(&mut state, &mut undo, &LegalAction::EndCombatPhase);
            }
        } else {
            apply_checked(&mut state, &mut undo, &LegalAction::EndCombatPhase);
        }
    }
    (state, undo)
}

fn hand_wounds(state: &GameState) -> usize {
    state.players[0]
        .hand
        .iter()
        .filter(|c| c.as_str() == CARD_WOUND)
        .count()
}

fn find_play_boa_powered(state: &GameState, undo: &UndoStack) -> Option<LegalAction> {
    legal_actions(state, undo).into_iter().find(|a| {
        matches!(
            a,
            LegalAction::PlayCardPowered { card_id, .. }
                if card_id.as_str() == CARD_BLOOD_OF_ANCIENTS
        )
    })
}

fn play_boa_powered_wound_to_discard(state: &mut GameState, undo: &mut UndoStack) {
    let play_boa = find_play_boa_powered(state, undo)
        .expect("Blood of Ancients powered should be legal");
    apply_checked(state, undo, &play_boa);
    // Choice 1 = wound to discard (preserves hand wounds).
    apply_checked(state, undo, &LegalAction::ResolveChoice { choice_index: 1 });
    assert!(matches!(
        &state.players[0].pending.active,
        Some(ActivePending::Choice(pc))
            if matches!(pc.resolution, ChoiceResolution::BloodPoweredAaSelect)
    ));
}

#[test]
fn blood_of_ancients_powered_excludes_regeneration_and_resolves_ice_shield_in_combat_block() {
    let (mut state, mut undo) =
        setup_solo_combat(303, Hero::Arythea, &[ENEMY_DIGGERS], CombatPhase::Block);
    state.source.dice.clear();
    state.players[0].pure_mana.clear();
    push_token(&mut state, ManaColor::Red);
    // Even with a spent Level 1 unit (making ReadyUnit resolvable), Regeneration is a Healing-icon
    // card and remains forbidden in combat.
    state.players[0].units.push(make_spent_peasants());
    state.offers.advanced_actions = vec![
        CardId::from(CARD_REGENERATION),
        CardId::from(CARD_ICE_SHIELD),
    ];
    state.players[0].hand = vec![
        CardId::from(CARD_BLOOD_OF_ANCIENTS),
        CardId::from(CARD_WOUND),
        CardId::from(CARD_WOUND),
    ];

    play_boa_powered_wound_to_discard(&mut state, &mut undo);

    let actions = legal_actions(&state, &undo);
    assert!(
        !actions.contains(&LegalAction::ResolveChoice { choice_index: 0 }),
        "Regeneration (index 0) must not be offered in Combat Block; actions={actions:?}"
    );
    assert!(
        actions.contains(&LegalAction::ResolveChoice { choice_index: 1 }),
        "Ice Shield (index 1) must remain offered in Combat Block; actions={actions:?}"
    );

    // Client pending options keep offer-aligned labels for the legal sparse index.
    let client = to_client_state(&state, &state.players[0].id);
    assert_eq!(
        client.players[0].pending.as_ref().unwrap().options[1],
        "Use Ice Shield's powered effect"
    );

    // Execution validation parity: directly forcing index 0 (Regeneration) must fail atomically.
    let snapshot_before = serde_json::to_value(&state).unwrap();
    let undo_depth_before = undo.depth();
    let forced_err = apply_forced(
        &mut state,
        &mut undo,
        &LegalAction::ResolveChoice { choice_index: 0 },
    );
    assert!(
        forced_err.is_err(),
        "Forcing Regeneration in BloodPoweredAaSelect during combat must fail"
    );
    assert_eq!(serde_json::to_value(&state).unwrap(), snapshot_before);
    assert_eq!(undo.depth(), undo_depth_before);
    assert_eq!(hand_wounds(&state), 2);
    assert_eq!(state.players[0].units[0].state, UnitState::Spent);

    // Selecting the legal combat AA (Ice Shield at index 1) succeeds and keeps the AA in offer.
    let events = apply_checked(
        &mut state,
        &mut undo,
        &LegalAction::ResolveChoice { choice_index: 1 },
    );
    assert!(events.iter().any(|e| matches!(
        e,
        GameEvent::ChoiceResolved {
            choice_index: 1,
            chosen_description: Some(desc),
            ..
        } if desc == "Use Ice Shield's powered effect"
    )));
    assert_eq!(state.players[0].combat_accumulator.block, 3);
    assert_eq!(state.players[0].combat_accumulator.block_elements.ice, 3);
    assert_eq!(hand_wounds(&state), 2);
    assert_eq!(state.players[0].units[0].state, UnitState::Spent);
    assert_eq!(
        state.offers.advanced_actions,
        vec![CardId::from(CARD_REGENERATION), CardId::from(CARD_ICE_SHIELD)]
    );
}

#[test]
fn blood_of_ancients_powered_excludes_power_of_crystals_in_combat() {
    let (mut state, mut undo) =
        setup_solo_combat(304, Hero::Arythea, &[ENEMY_DIGGERS], CombatPhase::Attack);
    state.source.dice.clear();
    state.players[0].pure_mana.clear();
    push_token(&mut state, ManaColor::Red);
    state.offers.advanced_actions = vec![
        CardId::from(CARD_POWER_OF_CRYSTALS),
        CardId::from(CARD_FIRE_BOLT),
    ];
    state.players[0].hand = vec![
        CardId::from(CARD_BLOOD_OF_ANCIENTS),
        CardId::from(CARD_WOUND),
    ];

    play_boa_powered_wound_to_discard(&mut state, &mut undo);

    let actions = legal_actions(&state, &undo);
    assert!(
        !actions.contains(&LegalAction::ResolveChoice { choice_index: 0 }),
        "Power of Crystals (index 0) must be excluded in combat; actions={actions:?}"
    );
    assert!(
        actions.contains(&LegalAction::ResolveChoice { choice_index: 1 }),
        "Fire Bolt (index 1) must be offered in Combat Attack; actions={actions:?}"
    );

    // Forced execution of Power of Crystals must be rejected atomically.
    let snapshot_before = serde_json::to_value(&state).unwrap();
    assert!(apply_forced(
        &mut state,
        &mut undo,
        &LegalAction::ResolveChoice { choice_index: 0 },
    )
    .is_err());
    assert_eq!(serde_json::to_value(&state).unwrap(), snapshot_before);

    // Fire Bolt resolves cleanly.
    apply_checked(
        &mut state,
        &mut undo,
        &LegalAction::ResolveChoice { choice_index: 1 },
    );
    assert_eq!(state.players[0].combat_accumulator.attack.ranged, 3);
    assert_eq!(
        state.players[0].combat_accumulator.attack.ranged_elements.fire,
        3
    );
    assert_eq!(hand_wounds(&state), 1);
}

#[test]
fn blood_of_ancients_powered_gated_when_no_offer_aa_is_combat_legal_for_phase() {
    // 1. All combat-forbidden offer ([Regeneration, Power of Crystals]) blocks play in Block.
    {
        let (mut state, undo) =
            setup_solo_combat(305, Hero::Arythea, &[ENEMY_DIGGERS], CombatPhase::Block);
        state.source.dice.clear();
        state.players[0].pure_mana.clear();
        push_token(&mut state, ManaColor::Red);
        state.offers.advanced_actions = vec![
            CardId::from(CARD_REGENERATION),
            CardId::from(CARD_POWER_OF_CRYSTALS),
        ];
        state.players[0].hand = vec![
            CardId::from(CARD_BLOOD_OF_ANCIENTS),
            CardId::from(CARD_WOUND),
        ];

        assert!(
            find_play_boa_powered(&state, &undo).is_none(),
            "Blood of Ancients powered must be blocked when only combat-forbidden AAs are offered"
        );
    }

    // 2. Audit #1928 offer ([Regeneration, Fire Bolt]) in Block: Regeneration is combat-forbidden
    //    and Fire Bolt (Ranged Attack) is dominated in Block -> Blood of Ancients powered blocked.
    {
        let (mut state, undo) =
            setup_solo_combat(306, Hero::Arythea, &[ENEMY_DIGGERS], CombatPhase::Block);
        state.source.dice.clear();
        state.players[0].pure_mana.clear();
        push_token(&mut state, ManaColor::Red);
        state.offers.advanced_actions = vec![
            CardId::from(CARD_REGENERATION),
            CardId::from(CARD_FIRE_BOLT),
        ];
        state.players[0].hand = vec![
            CardId::from(CARD_BLOOD_OF_ANCIENTS),
            CardId::from(CARD_WOUND),
        ];

        assert!(
            find_play_boa_powered(&state, &undo).is_none(),
            "Blood of Ancients powered must be blocked in Block when offer is [Regeneration, Fire Bolt]"
        );
    }

    // 3. Matched phase control: the exact same offer ([Regeneration, Fire Bolt]) IS playable in
    //    RangedSiege and Attack, offering ONLY Fire Bolt (index 1) and excluding Regeneration (0).
    for phase in [CombatPhase::RangedSiege, CombatPhase::Attack] {
        let (mut state, mut undo) =
            setup_solo_combat(307, Hero::Arythea, &[ENEMY_DIGGERS], phase);
        state.source.dice.clear();
        state.players[0].pure_mana.clear();
        push_token(&mut state, ManaColor::Red);
        state.offers.advanced_actions = vec![
            CardId::from(CARD_REGENERATION),
            CardId::from(CARD_FIRE_BOLT),
        ];
        state.players[0].hand = vec![
            CardId::from(CARD_BLOOD_OF_ANCIENTS),
            CardId::from(CARD_WOUND),
        ];

        play_boa_powered_wound_to_discard(&mut state, &mut undo);
        let actions = legal_actions(&state, &undo);
        assert!(
            !actions.contains(&LegalAction::ResolveChoice { choice_index: 0 }),
            "Regeneration must be excluded in {phase:?}"
        );
        assert!(
            actions.contains(&LegalAction::ResolveChoice { choice_index: 1 }),
            "Fire Bolt must be offered in {phase:?}"
        );
        apply_checked(
            &mut state,
            &mut undo,
            &LegalAction::ResolveChoice { choice_index: 1 },
        );
        assert_eq!(state.players[0].combat_accumulator.attack.ranged, 3);
        assert_eq!(hand_wounds(&state), 1);
    }
}

#[test]
fn blood_of_ancients_powered_refreshing_walk_allows_cumbersome_move_only_without_healing() {
    // Against non-cumbersome Diggers in Block: Move 4 is dominated -> Refreshing Walk blocked.
    {
        let (mut state, undo) =
            setup_solo_combat(308, Hero::Arythea, &[ENEMY_DIGGERS], CombatPhase::Block);
        state.source.dice.clear();
        state.players[0].pure_mana.clear();
        push_token(&mut state, ManaColor::Red);
        state.offers.advanced_actions = vec![CardId::from(CARD_REFRESHING_WALK)];
        state.players[0].hand = vec![
            CardId::from(CARD_BLOOD_OF_ANCIENTS),
            CardId::from(CARD_WOUND),
            CardId::from(CARD_WOUND),
        ];

        assert!(
            find_play_boa_powered(&state, &undo).is_none(),
            "Refreshing Walk must be dominated in Block without cumbersome enemy or MoveCardsInCombat"
        );
    }

    // Against cumbersome Orc Stonethrowers in Block: Move 4 IS useful, and combat branch grants
    // Move 4 only with zero healing.
    {
        let (mut state, mut undo) = setup_solo_combat(
            309,
            Hero::Arythea,
            &[ENEMY_ORC_STONETHROWERS],
            CombatPhase::Block,
        );
        state.source.dice.clear();
        state.players[0].pure_mana.clear();
        push_token(&mut state, ManaColor::Red);
        state.offers.advanced_actions = vec![CardId::from(CARD_REFRESHING_WALK)];
        state.players[0].hand = vec![
            CardId::from(CARD_BLOOD_OF_ANCIENTS),
            CardId::from(CARD_WOUND),
            CardId::from(CARD_WOUND),
        ];

        play_boa_powered_wound_to_discard(&mut state, &mut undo);
        apply_checked(
            &mut state,
            &mut undo,
            &LegalAction::ResolveChoice { choice_index: 0 },
        );
        assert_eq!(state.players[0].move_points, 4);
        assert_eq!(hand_wounds(&state), 2);
    }
}

#[test]
fn blood_of_ancients_powered_respects_combat_category_choice_relaxation() {
    // CardCategory::Combat Choice card (One With the Land: Choice[Move 4, Heal 2, TerrainBasedBlock]):
    // Allowed in Block (non-healing TerrainBasedBlock resolves without healing), dominated in Attack.
    {
        let (mut state, mut undo) =
            setup_solo_combat(310, Hero::Braevalar, &[ENEMY_DIGGERS], CombatPhase::Block);
        let pos = state.players[0].position.unwrap();
        state.map.hexes.get_mut(&pos.key()).unwrap().terrain = Terrain::Plains;
        state.source.dice.clear();
        state.players[0].pure_mana.clear();
        push_token(&mut state, ManaColor::Red);
        state.offers.advanced_actions = vec![CardId::from(CARD_BRAEVALAR_ONE_WITH_THE_LAND)];
        state.players[0].hand = vec![
            CardId::from(CARD_BLOOD_OF_ANCIENTS),
            CardId::from(CARD_WOUND),
            CardId::from(CARD_WOUND),
        ];

        play_boa_powered_wound_to_discard(&mut state, &mut undo);
        apply_checked(
            &mut state,
            &mut undo,
            &LegalAction::ResolveChoice { choice_index: 0 },
        );
        // Inner Choice filters GainHealing in combat; Move is dominated in Block -> TerrainBasedBlock
        // resolves cleanly (auto-selected or selectable) and grants Fire Block 2 on Plains (day).
        if let Some(ActivePending::Choice(_)) = state.players[0].pending.active {
            let block_choice = legal_actions(&state, &undo)
                .into_iter()
                .find(|a| matches!(a, LegalAction::ResolveChoice { .. }))
                .expect("expected legal TerrainBasedBlock choice");
            apply_checked(&mut state, &mut undo, &block_choice);
        }
        assert_eq!(state.players[0].combat_accumulator.block, 2);
        assert_eq!(state.players[0].combat_accumulator.block_elements.fire, 2);
        assert_eq!(hand_wounds(&state), 2);
    }

    {
        let (mut state, undo) =
            setup_solo_combat(311, Hero::Braevalar, &[ENEMY_DIGGERS], CombatPhase::Attack);
        state.source.dice.clear();
        state.players[0].pure_mana.clear();
        push_token(&mut state, ManaColor::Red);
        state.offers.advanced_actions = vec![CardId::from(CARD_BRAEVALAR_ONE_WITH_THE_LAND)];
        state.players[0].hand = vec![CardId::from(CARD_BLOOD_OF_ANCIENTS)];

        assert!(
            find_play_boa_powered(&state, &undo).is_none(),
            "One With the Land must be dominated in Combat Attack"
        );
    }
}

#[test]
fn blood_of_ancients_powered_enforces_post_payment_and_hand_card_parity_in_combat() {
    // 1. Pure Magic in Attack requires an extra Attack-payable Red mana after paying for Blood of Ancients.
    {
        let (mut state, undo) =
            setup_solo_combat(312, Hero::Arythea, &[ENEMY_DIGGERS], CombatPhase::Attack);
        state.source.dice.clear();
        state.players[0].pure_mana.clear();
        push_token(&mut state, ManaColor::Red);
        state.offers.advanced_actions = vec![
            CardId::from(CARD_REGENERATION),
            CardId::from(CARD_PURE_MAGIC),
        ];
        state.players[0].hand = vec![CardId::from(CARD_BLOOD_OF_ANCIENTS)];

        assert!(
            find_play_boa_powered(&state, &undo).is_none(),
            "Sole Red token cannot pay both Blood of Ancients and Pure Magic"
        );
    }

    {
        let (mut state, mut undo) =
            setup_solo_combat(313, Hero::Arythea, &[ENEMY_DIGGERS], CombatPhase::Attack);
        state.source.dice.clear();
        state.players[0].pure_mana.clear();
        push_token(&mut state, ManaColor::Red);
        push_token(&mut state, ManaColor::Red);
        state.offers.advanced_actions = vec![
            CardId::from(CARD_REGENERATION),
            CardId::from(CARD_PURE_MAGIC),
        ];
        state.players[0].hand = vec![CardId::from(CARD_BLOOD_OF_ANCIENTS)];

        play_boa_powered_wound_to_discard(&mut state, &mut undo);
        let actions = legal_actions(&state, &undo);
        assert!(!actions.contains(&LegalAction::ResolveChoice { choice_index: 0 }));
        assert!(actions.contains(&LegalAction::ResolveChoice { choice_index: 1 }));
        apply_checked(
            &mut state,
            &mut undo,
            &LegalAction::ResolveChoice { choice_index: 1 },
        );
        assert_eq!(state.players[0].combat_accumulator.attack.normal, 7);
        assert!(state.players[0].pure_mana.is_empty());
    }

    // 2. Training parity: blocked with no other action card; playable with 1 other action card both
    //    before and after Blood of Ancients leaves hand.
    {
        let (mut state, undo) =
            setup_solo_combat(314, Hero::Arythea, &[ENEMY_DIGGERS], CombatPhase::Block);
        state.source.dice.clear();
        state.players[0].pure_mana.clear();
        push_token(&mut state, ManaColor::Red);
        state.offers.advanced_actions = vec![
            CardId::from(CARD_REGENERATION),
            CardId::from(CARD_TRAINING),
        ];
        state.players[0].hand = vec![CardId::from(CARD_BLOOD_OF_ANCIENTS)];

        assert!(
            find_play_boa_powered(&state, &undo).is_none(),
            "Training needs another action card in hand besides Blood of Ancients"
        );
    }

    {
        let (mut state, mut undo) =
            setup_solo_combat(315, Hero::Arythea, &[ENEMY_DIGGERS], CombatPhase::Block);
        state.source.dice.clear();
        state.players[0].pure_mana.clear();
        push_token(&mut state, ManaColor::Red);
        state.offers.advanced_actions = vec![
            CardId::from(CARD_REGENERATION),
            CardId::from(CARD_TRAINING),
        ];
        state.players[0].hand = vec![
            CardId::from(CARD_BLOOD_OF_ANCIENTS),
            CardId::from(CARD_RAGE),
        ];

        play_boa_powered_wound_to_discard(&mut state, &mut undo);
        let actions = legal_actions(&state, &undo);
        assert!(!actions.contains(&LegalAction::ResolveChoice { choice_index: 0 }));
        assert!(actions.contains(&LegalAction::ResolveChoice { choice_index: 1 }));
        apply_checked(
            &mut state,
            &mut undo,
            &LegalAction::ResolveChoice { choice_index: 1 },
        );
        assert!(matches!(
            state.players[0].pending.active,
            Some(ActivePending::Training(_))
        ));
    }

    // 3. Maximal Effect in offer: blocked when the only other action card in hand is Regeneration
    //    or lacks discard-cost fodder (Ritual Attack alone); allowed with combat-legal Rage in hand.
    {
        let (mut state, undo) =
            setup_solo_combat(316, Hero::Arythea, &[ENEMY_DIGGERS], CombatPhase::Attack);
        state.source.dice.clear();
        state.players[0].pure_mana.clear();
        push_token(&mut state, ManaColor::Red);
        state.offers.advanced_actions = vec![CardId::from(CARD_MAXIMAL_EFFECT)];
        state.players[0].hand = vec![
            CardId::from(CARD_BLOOD_OF_ANCIENTS),
            CardId::from(CARD_REGENERATION),
        ];

        assert!(
            find_play_boa_powered(&state, &undo).is_none(),
            "Maximal Effect in offer must not be enabled in combat when only Regeneration is in hand"
        );

        state.players[0].hand = vec![
            CardId::from(CARD_BLOOD_OF_ANCIENTS),
            CardId::from(CARD_RITUAL_ATTACK),
        ];
        assert!(
            find_play_boa_powered(&state, &undo).is_none(),
            "Maximal Effect in offer must not be enabled when Ritual Attack has no card left to throw away"
        );
    }

    {
        let (mut state, mut undo) =
            setup_solo_combat(317, Hero::Arythea, &[ENEMY_DIGGERS], CombatPhase::Attack);
        state.source.dice.clear();
        state.players[0].pure_mana.clear();
        push_token(&mut state, ManaColor::Red);
        state.offers.advanced_actions = vec![CardId::from(CARD_MAXIMAL_EFFECT)];
        state.players[0].hand = vec![
            CardId::from(CARD_BLOOD_OF_ANCIENTS),
            CardId::from(CARD_RAGE),
        ];

        play_boa_powered_wound_to_discard(&mut state, &mut undo);
        assert!(legal_actions(&state, &undo)
            .contains(&LegalAction::ResolveChoice { choice_index: 0 }));
    }
}

#[test]
fn blood_of_ancients_powered_enforces_pvp_combat_and_assign_damage_guards() {
    // 1. PvP Melee Attack: combat_phase_for_state maps PvP sub-phase -> excludes Regeneration.
    {
        let mut state = create_two_player_game(318, Hero::Arythea, Hero::Tovak);
        state.round_phase = RoundPhase::PlayerTurns;
        state.source.dice.clear();
        state.players[0].pure_mana.clear();
        push_token(&mut state, ManaColor::Red);
        state.offers.advanced_actions = vec![
            CardId::from(CARD_REGENERATION),
            CardId::from(CARD_FIRE_BOLT),
        ];
        state.players[0].hand = vec![
            CardId::from(CARD_BLOOD_OF_ANCIENTS),
            CardId::from(CARD_WOUND),
        ];
        let p0_id = state.players[0].id.clone();
        let p1_id = state.players[1].id.clone();
        state.pvp_combat = Some(Box::new(PvpCombatState {
            aggressor_id: p0_id.clone(),
            aggressor_idx: 0,
            defender_id: p1_id,
            defender_idx: 1,
            combat_hex_coord: HexCoord::new(0, 0),
            aggressor_origin: None,
            is_at_fortified_site: false,
            phase: PvpCombatPhase::Melee,
            sub_phase: PvpSubPhase::Attack,
            current_attacker_id: Some(p0_id),
            defender_attendance: None,
            consecutive_passes: 0,
            pre_attendance_plunder_checked: false,
            pending_attack: None,
            swiftness_removed: false,
            current_attack_unit_ids: Vec::new(),
            current_attack_unit_pools: Default::default(),
            current_block_unit_ids: Vec::new(),
            current_attack_mana_spent: 0,
            last_block_reduced_to_zero_by: None,
            blocked_units_by_player: Default::default(),
            blocked_enemy_counts_by_player: Default::default(),
            possessed_attacks: Default::default(),
            deferred_melee_attacks: Default::default(),
            wounds_to_hand_by_player: Default::default(),
            non_enemy_wounds_to_hand_pre_attack: Default::default(),
        }));
        let mut undo = UndoStack::new();

        play_boa_powered_wound_to_discard(&mut state, &mut undo);
        let actions = legal_actions(&state, &undo);
        assert!(!actions.contains(&LegalAction::ResolveChoice { choice_index: 0 }));
        assert!(actions.contains(&LegalAction::ResolveChoice { choice_index: 1 }));
        assert!(apply_forced(
            &mut state,
            &mut undo,
            &LegalAction::ResolveChoice { choice_index: 0 },
        )
        .is_err());
        apply_checked(
            &mut state,
            &mut undo,
            &LegalAction::ResolveChoice { choice_index: 1 },
        );
        assert_eq!(state.players[0].combat_accumulator.attack.ranged, 3);
        assert_eq!(hand_wounds(&state), 1);
    }

    // 2. AssignDamage: no offer AA is enumerated or executable in BloodPoweredAaSelect.
    {
        let (mut state, mut undo) = setup_solo_combat(
            319,
            Hero::Arythea,
            &[ENEMY_DIGGERS],
            CombatPhase::AssignDamage,
        );
        state.offers.advanced_actions = vec![CardId::from(CARD_ICE_SHIELD)];
        state.players[0].pending.active = Some(ActivePending::Choice(PendingChoice {
            card_id: Some(CardId::from(CARD_BLOOD_OF_ANCIENTS)),
            skill_id: None,
            unit_instance_id: None,
            options: vec![CardEffect::Noop],
            continuation: Vec::new(),
            movement_bonus_applied: false,
            resolution: ChoiceResolution::BloodPoweredAaSelect,
        }));

        let actions = legal_actions(&state, &undo);
        assert!(
            !actions
                .iter()
                .any(|a| matches!(a, LegalAction::ResolveChoice { .. })),
            "AssignDamage must not emit ResolveChoice for BloodPoweredAaSelect; actions={actions:?}"
        );
        assert!(apply_forced(
            &mut state,
            &mut undo,
            &LegalAction::ResolveChoice { choice_index: 0 },
        )
        .is_err());
    }
}

#[test]
fn control_blood_of_ancients_powered_offers_regeneration_and_power_of_crystals_outside_combat() {
    // 1. Outside combat, Regeneration and Power of Crystals are both offered, and Regeneration heals.
    {
        let (mut state, mut undo) = setup_solo_turn(320, Hero::Arythea);
        state.source.dice.clear();
        state.players[0].pure_mana.clear();
        push_token(&mut state, ManaColor::Red);
        state.offers.advanced_actions = vec![
            CardId::from(CARD_REGENERATION),
            CardId::from(CARD_POWER_OF_CRYSTALS),
        ];
        state.players[0].hand = vec![
            CardId::from(CARD_BLOOD_OF_ANCIENTS),
            CardId::from(CARD_WOUND),
            CardId::from(CARD_WOUND),
        ];

        play_boa_powered_wound_to_discard(&mut state, &mut undo);
        let actions = legal_actions(&state, &undo);
        assert!(
            actions.contains(&LegalAction::ResolveChoice { choice_index: 0 }),
            "Regeneration must be offered outside combat"
        );
        assert!(
            actions.contains(&LegalAction::ResolveChoice { choice_index: 1 }),
            "Power of Crystals must be offered outside combat"
        );

        apply_checked(
            &mut state,
            &mut undo,
            &LegalAction::ResolveChoice { choice_index: 0 },
        );
        assert_eq!(
            hand_wounds(&state),
            0,
            "Regeneration via Blood of Ancients Powered outside combat must heal 2 hand wounds"
        );
    }

    // 2. Self-recursion guard: Blood of Ancients itself in the offer is never eligible.
    {
        let (mut state, undo) = setup_solo_turn(321, Hero::Arythea);
        state.source.dice.clear();
        state.players[0].pure_mana.clear();
        push_token(&mut state, ManaColor::Red);
        state.offers.advanced_actions = vec![CardId::from(CARD_BLOOD_OF_ANCIENTS)];
        state.players[0].hand = vec![CardId::from(CARD_BLOOD_OF_ANCIENTS)];

        assert!(
            find_play_boa_powered(&state, &undo).is_none(),
            "Blood of Ancients itself in the AA offer must not recurse or be playable"
        );
    }
}
