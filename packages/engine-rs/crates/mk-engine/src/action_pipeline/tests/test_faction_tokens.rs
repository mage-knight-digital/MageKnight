//! Integration and edge-case tests for Shades of Tezla Faction Token core lifecycle (`#526`).

use std::collections::BTreeMap;
use super::*;
use crate::legal_actions::enumerate_legal_actions;
use arrayvec::ArrayVec;
use mk_data::cards::{CARD_MARCH, CARD_SHIELD_BASH, CARD_WHIRLWIND, CARD_WOUND};
use mk_data::enemies::{
    ENEMY_AIR_ELEMENTAL, ENEMY_CENTAUR_OUTRIDERS, ENEMY_DIGGERS, ENEMY_ELVEN_PROTECTORS,
    ENEMY_FIRE_ELEMENTAL, ENEMY_GIBBERING_GHOULS, ENEMY_PROWLERS, ENEMY_SKELETAL_WARRIORS,
    ENEMY_VAMPIRE,
};
use mk_data::enemy_piles::format_enemy_token_id;
use mk_data::faction_tokens::{
    create_faction_token_piles, FACTION_TOKEN_INTERACTION_FAME,
    FACTION_TOKEN_INTERACTION_INFLUENCE, FIRE_GEM, ICE_SHARD, VAMPIRIC_CHALICE, VIAL_OF_TOXIN,
};
use mk_data::scenarios::SCENARIO_FIRST_RECONNAISSANCE;
use mk_data::units::UNIT_DELPHANA_MASTERS;
use mk_types::events::GameEvent;
use mk_types::hex::HexCoord;
use mk_types::ids::{EnemyId, FactionTokenId, UnitId, UnitInstanceId};

const TEST_SUMMONED_INSTANCE: &str = "summoned_0";
const TEST_SUMMONER_INSTANCE: &str = "summoner_0";
const TEST_MOD_BURNING_SHIELD: &str = "burning_shield";
const TEST_MOD_DEFEAT_IF_BLOCKED: &str = "defeat_if_blocked";
const TEST_ENEMY_INSTANCE_0: &str = "enemy_0";
const TEST_ENEMY_INSTANCE_1: &str = "enemy_1";
const TEST_UNIT_INSTANCE_0: &str = "unit_0";
use mk_types::modifier::{
    BurningShieldMode, ModifierDuration, ModifierEffect, ModifierScope, ModifierSource,
};
use mk_types::scoring::{
    AchievementMode, AchievementsConfig, BaseScoreMode, ExpansionId, ScenarioScoringConfig,
};

fn shades_of_tezla_config() -> ScenarioConfig {
    let mut config = mk_data::scenarios::first_reconnaissance();
    config.enabled_expansions = vec![ExpansionId::ShadesOfTezla];
    config
}

fn setup_sot_playing_game(seed: u32, hand: Vec<&str>) -> GameState {
    let mut state = crate::setup::create_solo_game_with_scenario(
        seed,
        Hero::Arythea,
        shades_of_tezla_config(),
        SCENARIO_FIRST_RECONNAISSANCE,
    );
    state.round_phase = RoundPhase::PlayerTurns;
    state.players[0].hand = hand.into_iter().map(CardId::from).collect();
    state
}

fn enter_combat_with(state: &mut GameState, player_idx: usize, enemy_ids: &[&str]) {
    let tokens: Vec<EnemyTokenId> = enemy_ids
        .iter()
        .map(|id| EnemyTokenId::from(format!("{id}_1")))
        .collect();
    crate::combat::execute_enter_combat(
        state,
        player_idx,
        &tokens,
        false,
        None,
        Default::default(),
    )
    .unwrap();
}

// =============================================================================
// Edge Case 1: Duplicate token acquired same turn + 1-per-name-per-turn
// =============================================================================

#[test]
fn duplicate_token_same_turn_and_one_per_name_per_turn_restrictions() {
    let mut state = setup_sot_playing_game(42, vec![CARD_MARCH]);
    let mut undo = UndoStack::new();
    let fire_gem = FactionTokenId::from(FIRE_GEM);

    // Player already owns FIRE_GEM from an earlier turn.
    state.players[0].faction_tokens.push(OwnedFactionToken {
        token_id: fire_gem.clone(),
        acquired_this_turn: false,
    });
    // Guarantee the top Elementalist token drawn from combat is a second FIRE_GEM.
    state.faction_tokens.elementalist_draw.insert(0, fire_gem.clone());

    // Enter combat with an Elementalist enemy and defeat it via ResolveAttack.
    enter_combat_with(&mut state, 0, &[ENEMY_CENTAUR_OUTRIDERS]);
    {
        let combat = state.combat.as_mut().unwrap();
        combat.phase = CombatPhase::Attack;
        combat.declared_attack_targets = Some(vec![combat.enemies[0].instance_id.clone()]);
        combat.declared_attack_type = Some(CombatType::Melee);
    }
    state.players[0].combat_accumulator = Default::default();
    state.players[0].combat_accumulator.attack.normal = 10;
    state.players[0].combat_accumulator.attack.normal_elements.physical = 10;

    let epoch = state.action_epoch;
    let p0_id = state.players[0].id.clone();
    let res = apply_legal_action(&mut state, &mut undo, 0, &LegalAction::ResolveAttack, epoch)
        .unwrap();
    assert!(
        res.events.iter().any(|e| matches!(
            e,
            GameEvent::FactionTokenDrawn { player_id, token_id, faction }
                if player_id == &p0_id
                    && token_id == &fire_gem
                    && *faction == Faction::Elementalist
        )),
        "Defeating Elementalist enemy must emit FactionTokenDrawn"
    );

    // Exit combat to normal turn and begin interacting.
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndCombatPhase, epoch).unwrap();
    assert!(state.combat.is_none());
    assert_eq!(state.players[0].faction_tokens.len(), 2);
    assert!(!state.players[0].faction_tokens[0].acquired_this_turn);
    assert!(state.players[0].faction_tokens[1].acquired_this_turn);

    state.players[0].flags.insert(PlayerFlags::IS_INTERACTING);

    // Enumeration must deduplicate the two FIRE_GEM entries to 1 Fame + 1 Influence action.
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let fire_gem_discards: Vec<_> = legal
        .actions
        .iter()
        .filter(|a| matches!(
            a,
            LegalAction::DiscardFactionTokenForBonus { token_id, .. } if token_id == &fire_gem
        ))
        .collect();
    assert_eq!(
        fire_gem_discards.len(),
        2,
        "Older usable FIRE_GEM should yield exactly 1 Fame + 1 Influence discard option"
    );

    // Discard the older FIRE_GEM for +3 Influence.
    let inf_before = state.players[0].influence_points;
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::DiscardFactionTokenForBonus {
            token_id: fire_gem.clone(),
            bonus: FactionTokenDiscardBonus::Influence,
        },
        epoch,
    )
    .unwrap();
    assert_eq!(
        state.players[0].influence_points,
        inf_before + FACTION_TOKEN_INTERACTION_INFLUENCE
    );
    assert_eq!(state.players[0].faction_tokens.len(), 1);
    assert!(
        state.players[0].faction_tokens[0].acquired_this_turn,
        "Only the newly drawn copy should remain"
    );
    assert!(state.players[0].used_faction_tokens_this_turn.contains(&fire_gem));
    assert!(state.faction_tokens.elementalist_discard.contains(&fire_gem));

    // Remaining copy is blocked by BOTH used_faction_tokens_this_turn AND acquired_this_turn.
    let legal_after = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(!legal_after.actions.iter().any(|a| matches!(
        a,
        LegalAction::DiscardFactionTokenForBonus { token_id, .. } if token_id == &fire_gem
    )));
    let blocked_epoch = state.action_epoch;
    assert!(apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::DiscardFactionTokenForBonus {
            token_id: fire_gem.clone(),
            bonus: FactionTokenDiscardBonus::Fame,
        },
        blocked_epoch,
    )
    .is_err());

    // Even if we manually clear used_faction_tokens_this_turn, acquired_this_turn still blocks it.
    state.players[0].used_faction_tokens_this_turn.clear();
    assert!(!crate::faction_tokens::can_discard_faction_token_for_bonus(
        &state,
        0,
        &fire_gem
    ));
    let blocked_epoch = state.action_epoch;
    assert!(apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::DiscardFactionTokenForBonus {
            token_id: fire_gem.clone(),
            bonus: FactionTokenDiscardBonus::Fame,
        },
        blocked_epoch,
    )
    .is_err());

    // After EndTurn, the remaining copy unlocks (acquired_this_turn = false) and becomes usable!
    state.players[0].used_faction_tokens_this_turn.push(fire_gem.clone());
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndTurn, epoch).unwrap();
    assert!(state.players[0].used_faction_tokens_this_turn.is_empty());
    assert_eq!(state.players[0].faction_tokens.len(), 1);
    assert!(!state.players[0].faction_tokens[0].acquired_this_turn);
    state.players[0].flags.insert(PlayerFlags::IS_INTERACTING);
    assert!(crate::faction_tokens::can_discard_faction_token_for_bonus(
        &state,
        0,
        &fire_gem
    ));
}

#[test]
fn two_prior_turn_copies_same_name_cooldown_blocks_second_copy() {
    let mut state = setup_sot_playing_game(43, vec![CARD_MARCH]);
    let mut undo = UndoStack::new();
    let fire_gem = FactionTokenId::from(FIRE_GEM);

    // Player owns TWO prior-turn copies of FIRE_GEM (both acquired_this_turn = false).
    state.players[0].faction_tokens.push(OwnedFactionToken {
        token_id: fire_gem.clone(),
        acquired_this_turn: false,
    });
    state.players[0].faction_tokens.push(OwnedFactionToken {
        token_id: fire_gem.clone(),
        acquired_this_turn: false,
    });
    state.players[0].flags.insert(PlayerFlags::IS_INTERACTING);

    let fame_before = state.players[0].fame;
    let inf_before = state.players[0].influence_points;

    // Discard one prior-turn copy for +1 Fame.
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::DiscardFactionTokenForBonus {
            token_id: fire_gem.clone(),
            bonus: FactionTokenDiscardBonus::Fame,
        },
        epoch,
    )
    .unwrap();
    assert_eq!(
        state.players[0].fame,
        fame_before + FACTION_TOKEN_INTERACTION_FAME as i32
    );
    assert_eq!(state.players[0].faction_tokens.len(), 1);
    assert!(!state.players[0].faction_tokens[0].acquired_this_turn);
    assert_eq!(state.players[0].used_faction_tokens_this_turn, vec![fire_gem.clone()]);
    assert_eq!(state.faction_tokens.elementalist_discard.len(), 1);

    // Enumeration must omit the second prior-turn copy due to same-name per-turn limit.
    let legal_after = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(!legal_after.actions.iter().any(|a| matches!(
        a,
        LegalAction::DiscardFactionTokenForBonus { token_id, .. }
            | LegalAction::UseFactionToken { token_id }
            if token_id == &fire_gem
    )));

    // Forced execution must reject without mutating ownership, discard pile, or bonuses.
    let blocked_epoch = state.action_epoch;
    assert!(apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::DiscardFactionTokenForBonus {
            token_id: fire_gem.clone(),
            bonus: FactionTokenDiscardBonus::Influence,
        },
        blocked_epoch,
    )
    .is_err());
    assert_eq!(
        state.players[0].fame,
        fame_before + FACTION_TOKEN_INTERACTION_FAME as i32
    );
    assert_eq!(state.players[0].influence_points, inf_before);
    assert_eq!(state.players[0].faction_tokens.len(), 1);
    assert!(!state.players[0].faction_tokens[0].acquired_this_turn);
    assert_eq!(state.faction_tokens.elementalist_discard.len(), 1);

    // Play a card sideways so minimum turn requirement is met, then end turn to unlock remaining copy.
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardSideways {
            hand_index: 0,
            card_id: CardId::from(CARD_MARCH),
            sideways_as: SidewaysAs::Influence,
        },
        epoch,
    )
    .unwrap();
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndTurn, epoch).unwrap();
    assert!(state.players[0].used_faction_tokens_this_turn.is_empty());
    state.players[0].flags.insert(PlayerFlags::IS_INTERACTING);
    assert!(crate::faction_tokens::can_discard_faction_token_for_bonus(
        &state,
        0,
        &fire_gem
    ));
}

// =============================================================================
// Edge Case 2: Summoned enemy, empty-pile reshuffle, & undo checkpoint parity
// =============================================================================

#[test]
fn summoned_faction_enemy_draws_no_token_and_reshuffle_with_undo_checkpoint() {
    let mut state = setup_sot_playing_game(7, vec![CARD_MARCH]);
    let mut undo = UndoStack::new();
    let vampiric_chalice = FactionTokenId::from(VAMPIRIC_CHALICE);

    // 1. Summoned Dark Crusaders enemy draws NO token.
    enter_combat_with(&mut state, 0, &[ENEMY_DIGGERS]);
    {
        let combat = state.combat.as_mut().unwrap();
        combat.enemies[0] = CombatEnemy {
            instance_id: CombatInstanceId::from(TEST_SUMMONED_INSTANCE),
            enemy_id: EnemyId::from(ENEMY_VAMPIRE),
            is_blocked: false,
            is_defeated: false,
            damage_assigned: false,
            is_required_for_conquest: false,
            summoned_by_instance_id: Some(CombatInstanceId::from(TEST_SUMMONER_INSTANCE)),
            is_summoner_hidden: false,
            attacks_blocked: vec![false],
            attacks_damage_assigned: vec![false],
            attacks_cancelled: vec![false],
            origin: CombatEnemyOrigin::Summoned {
                token_id: EnemyTokenId::from(format_enemy_token_id(ENEMY_VAMPIRE, 1)),
                color: EnemyColor::Brown,
            },
        };
        combat.phase = CombatPhase::Attack;
        combat.declared_attack_targets = Some(vec![CombatInstanceId::from(TEST_SUMMONED_INSTANCE)]);
        combat.declared_attack_type = Some(CombatType::Melee);
    }
    state.players[0].combat_accumulator = Default::default();
    state.players[0].combat_accumulator.attack.normal = 20;
    state.players[0].combat_accumulator.attack.normal_elements.physical = 20;

    // Save a reversible undo snapshot right before ResolveAttack.
    undo.save(&state);
    assert!(undo.can_undo());

    let epoch = state.action_epoch;
    let res = apply_legal_action(&mut state, &mut undo, 0, &LegalAction::ResolveAttack, epoch)
        .unwrap();
    assert!(
        state.combat.as_ref().unwrap().enemies[0].is_defeated,
        "Summoned Vampire must actually be defeated"
    );
    assert_eq!(state.players[0].enemies_defeated_this_turn, 0);
    assert!(state.players[0].faction_tokens.is_empty());
    assert!(!res
        .events
        .iter()
        .any(|e| matches!(e, GameEvent::FactionTokenDrawn { .. })));
    assert!(
        undo.can_undo(),
        "Defeating summoned enemy drew no hidden token, so undo remains available"
    );

    // 2. Non-summoned faction enemy with empty draw pile reshuffles discard and sets undo checkpoint.
    state.combat = None;
    state.faction_tokens.dark_crusaders_draw.clear();
    state.faction_tokens.dark_crusaders_discard = vec![vampiric_chalice.clone()];
    enter_combat_with(&mut state, 0, &[ENEMY_SKELETAL_WARRIORS]);
    {
        let combat = state.combat.as_mut().unwrap();
        combat.phase = CombatPhase::Attack;
        combat.declared_attack_targets = Some(vec![combat.enemies[0].instance_id.clone()]);
        combat.declared_attack_type = Some(CombatType::Melee);
    }
    state.players[0].combat_accumulator = Default::default();
    state.players[0].combat_accumulator.attack.normal = 10;
    state.players[0].combat_accumulator.attack.normal_elements.physical = 10;
    undo.save(&state);
    assert!(undo.can_undo());

    let epoch = state.action_epoch;
    let res = apply_legal_action(&mut state, &mut undo, 0, &LegalAction::ResolveAttack, epoch)
        .unwrap();
    assert!(state.combat.as_ref().unwrap().enemies[0].is_defeated);
    assert_eq!(state.players[0].enemies_defeated_this_turn, 1);
    assert_eq!(state.players[0].faction_tokens.len(), 1);
    assert_eq!(state.players[0].faction_tokens[0].token_id, vampiric_chalice);
    assert!(state.faction_tokens.dark_crusaders_draw.is_empty());
    assert!(state.faction_tokens.dark_crusaders_discard.is_empty());
    assert!(res.events.iter().any(|e| matches!(
        e,
        GameEvent::FactionTokenDrawn { token_id, faction, .. }
            if token_id == &vampiric_chalice && *faction == Faction::DarkCrusaders
    )));
    assert!(
        !undo.can_undo(),
        "Drawing a hidden faction token must set an undo checkpoint"
    );

    // 3. Defeating another faction enemy when BOTH draw and discard are empty returns None cleanly.
    state.combat = None;
    state.players[0].faction_tokens.clear();
    enter_combat_with(&mut state, 0, &[ENEMY_VAMPIRE]);
    {
        let combat = state.combat.as_mut().unwrap();
        combat.phase = CombatPhase::Attack;
        combat.declared_attack_targets = Some(vec![combat.enemies[0].instance_id.clone()]);
        combat.declared_attack_type = Some(CombatType::Melee);
    }
    state.players[0].combat_accumulator = Default::default();
    state.players[0].combat_accumulator.attack.normal = 20;
    state.players[0].combat_accumulator.attack.normal_elements.physical = 20;
    undo.save(&state);
    assert!(undo.can_undo());
    let epoch = state.action_epoch;
    let res = apply_legal_action(&mut state, &mut undo, 0, &LegalAction::ResolveAttack, epoch)
        .unwrap();
    assert!(
        state.combat.as_ref().unwrap().enemies[0].is_defeated,
        "Eligible Dark Crusaders enemy must actually be defeated"
    );
    assert_eq!(state.players[0].enemies_defeated_this_turn, 2);
    assert!(state.faction_tokens.dark_crusaders_draw.is_empty());
    assert!(state.faction_tokens.dark_crusaders_discard.is_empty());
    assert!(state.players[0].faction_tokens.is_empty());
    assert!(!res
        .events
        .iter()
        .any(|e| matches!(e, GameEvent::FactionTokenDrawn { .. })));
    assert!(
        undo.can_undo(),
        "Defeating faction enemy when both piles are empty drew no token, so undo remains available"
    );
}

#[test]
fn other_defeat_paths_set_checkpoint_and_interaction_discard_is_reversible_via_undo() {
    let ice_shard = FactionTokenId::from(ICE_SHARD);

    // Path A: BurningShieldMode::Destroy in DeclareBlock
    {
        let mut state = setup_sot_playing_game(11, vec![CARD_MARCH]);
        let mut undo = UndoStack::new();
        enter_combat_with(&mut state, 0, &[ENEMY_CENTAUR_OUTRIDERS]);
        state.combat.as_mut().unwrap().phase = CombatPhase::Block;
        state.players[0].combat_accumulator.block_elements.ice = 10;
        let pid = state.players[0].id.clone();
        crate::modifiers::push_modifier(
            &mut state,
            0,
            TEST_MOD_BURNING_SHIELD,
            ModifierSource::Card {
                card_id: CardId::from(CARD_SHIELD_BASH),
                player_id: pid,
            },
            ModifierDuration::Combat,
            ModifierScope::SelfScope,
            ModifierEffect::BurningShieldActive {
                mode: BurningShieldMode::Destroy,
                block_value: 0,
                attack_value: 0,
            },
        );
        undo.save(&state);
        assert!(undo.can_undo());

        let enemy_id = state.combat.as_ref().unwrap().enemies[0].instance_id.clone();
        let epoch = state.action_epoch;
        apply_legal_action(
            &mut state,
            &mut undo,
            0,
            &LegalAction::DeclareBlock {
                enemy_instance_id: enemy_id,
                attack_index: 0,
            },
            epoch,
        )
        .unwrap();
        assert_eq!(state.players[0].faction_tokens.len(), 1);
        assert!(!undo.can_undo(), "BurningShield destroy draw must checkpoint undo");
    }

    // Path B: DefeatIfBlocked in EndCombatPhase(Block)
    {
        let mut state = setup_sot_playing_game(12, vec![CARD_MARCH]);
        let mut undo = UndoStack::new();
        enter_combat_with(&mut state, 0, &[ENEMY_CENTAUR_OUTRIDERS]);
        let enemy_inst = state.combat.as_ref().unwrap().enemies[0].instance_id.clone();
        {
            let combat = state.combat.as_mut().unwrap();
            combat.phase = CombatPhase::Block;
            combat.enemies[0].attacks_blocked[0] = true;
            combat.enemies[0].is_blocked = true;
        }
        let pid = state.players[0].id.clone();
        crate::modifiers::push_modifier(
            &mut state,
            0,
            TEST_MOD_DEFEAT_IF_BLOCKED,
            ModifierSource::Card {
                card_id: CardId::from(CARD_MARCH),
                player_id: pid,
            },
            ModifierDuration::Combat,
            ModifierScope::OneEnemy {
                enemy_id: enemy_inst.as_str().to_string(),
            },
            ModifierEffect::DefeatIfBlocked,
        );
        undo.save(&state);
        let epoch = state.action_epoch;
        apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndCombatPhase, epoch).unwrap();
        assert_eq!(state.players[0].faction_tokens.len(), 1);
        assert!(!undo.can_undo(), "DefeatIfBlocked draw must checkpoint undo");
    }

    // Path C: Real spell action paths (powered Whirlwind: 1 eligible auto-resolve & 2 eligible pending)
    // and real unit SelectCombatEnemy activation path (execute_unit_ability: 1 & 2 eligible).
    {
        // C1: Powered Whirlwind with 1 eligible faction enemy (auto-resolve via spells::resolve_select_combat_enemy)
        let mut state = setup_sot_playing_game(13, vec![CARD_WHIRLWIND]);
        state.time_of_day = TimeOfDay::Night;
        state.source.dice.clear();
        state.players[0].pure_mana = [ManaColor::White, ManaColor::Black]
            .into_iter()
            .map(|color| ManaToken {
                color,
                source: ManaTokenSource::Effect,
                cannot_power_spells: false,
            })
            .collect();
        enter_combat_with(&mut state, 0, &[ENEMY_CENTAUR_OUTRIDERS]);
        let mut undo = UndoStack::new();
        undo.save(&state);
        assert!(undo.can_undo());

        let epoch = state.action_epoch;
        let res = apply_legal_action(
            &mut state,
            &mut undo,
            0,
            &LegalAction::PlayCardPowered {
                hand_index: 0,
                card_id: CardId::from(CARD_WHIRLWIND),
                mana_color: Some(BasicManaColor::White),
            },
            epoch,
        )
        .unwrap();
        assert!(state.combat.as_ref().unwrap().enemies[0].is_defeated);
        assert_eq!(state.players[0].faction_tokens.len(), 1);
        assert!(res.events.iter().any(|e| matches!(
            e,
            GameEvent::FactionTokenDrawn { faction: Faction::Elementalist, .. }
        )));
        assert!(
            !undo.can_undo(),
            "Powered Whirlwind auto-resolve defeat must forward undo and checkpoint"
        );
    }

    {
        // C2: Powered Whirlwind with 2 eligible faction enemies (pending selection via units::apply_resolve_select_enemy)
        let mut state = setup_sot_playing_game(15, vec![CARD_WHIRLWIND]);
        state.time_of_day = TimeOfDay::Night;
        state.source.dice.clear();
        state.players[0].pure_mana = [ManaColor::White, ManaColor::Black]
            .into_iter()
            .map(|color| ManaToken {
                color,
                source: ManaTokenSource::Effect,
                cannot_power_spells: false,
            })
            .collect();
        enter_combat_with(&mut state, 0, &[ENEMY_CENTAUR_OUTRIDERS, ENEMY_ELVEN_PROTECTORS]);
        let mut undo = UndoStack::new();

        let epoch = state.action_epoch;
        let play_res = apply_legal_action(
            &mut state,
            &mut undo,
            0,
            &LegalAction::PlayCardPowered {
                hand_index: 0,
                card_id: CardId::from(CARD_WHIRLWIND),
                mana_color: Some(BasicManaColor::White),
            },
            epoch,
        )
        .unwrap();
        assert!(matches!(
            state.players[0].pending.active,
            Some(ActivePending::SelectCombatEnemy { .. })
        ));
        assert!(state.players[0].faction_tokens.is_empty());
        assert!(play_res.events.iter().all(|e| !matches!(e, GameEvent::FactionTokenDrawn { .. })));
        assert!(undo.can_undo(), "Pending SelectCombatEnemy creation remains undoable");

        let epoch = state.action_epoch;
        let resolve_res = apply_legal_action(
            &mut state,
            &mut undo,
            0,
            &LegalAction::ResolveChoice { choice_index: 0 },
            epoch,
        )
        .unwrap();
        assert!(state.combat.as_ref().unwrap().enemies[0].is_defeated);
        assert_eq!(state.players[0].faction_tokens.len(), 1);
        assert!(resolve_res.events.iter().any(|e| matches!(
            e,
            GameEvent::FactionTokenDrawn { faction: Faction::Elementalist, .. }
        )));
        assert!(
            !undo.can_undo(),
            "Resolving SelectCombatEnemy pending choice must forward undo and checkpoint"
        );
    }

    {
        // C3: Real ActivateUnit on registered UNIT_DELPHANA_MASTERS (red defeat_if_blocked, index 1):
        // 1 eligible auto-resolve & 2 eligible pending selection.
        // Selecting target applies DefeatIfBlocked without drawing a token; blocking + ending
        // Block phase defeats the enemy, draws 1 Elementalist token, emits FactionTokenDrawn, and clears Undo.
        let unit_inst = UnitInstanceId::from(TEST_UNIT_INSTANCE_0);
        let setup_delphana_block = |seed: u32, enemies: &[&str]| {
            let mut state = setup_sot_playing_game(seed, vec![CARD_MARCH]);
            enter_combat_with(&mut state, 0, enemies);
            state.combat.as_mut().unwrap().phase = CombatPhase::Block;
            state.players[0].units.push(PlayerUnit {
                instance_id: unit_inst.clone(),
                unit_id: UnitId::from(UNIT_DELPHANA_MASTERS),
                level: 4,
                state: UnitState::Ready,
                wounded: false,
                poisoned: false,
                used_resistance_this_combat: false,
                used_ability_indices: Vec::new(),
                mana_token: None,
            });
            state.players[0].pure_mana.push(ManaToken {
                color: ManaColor::Red,
                source: ManaTokenSource::Effect,
                cannot_power_spells: false,
            });
            state.players[0].combat_accumulator.block = 20;
            state.players[0].combat_accumulator.block_elements.physical = 20;
            state
        };

        // 1 eligible enemy -> ActivateUnit auto-resolves without drawing a token;
        // blocking + EndCombatPhase defeats and checkpoints Undo.
        let mut state_one = setup_delphana_block(16, &[ENEMY_CENTAUR_OUTRIDERS]);
        let mut undo_one = UndoStack::new();
        undo_one.save(&state_one);
        assert!(undo_one.can_undo());

        let epoch = state_one.action_epoch;
        apply_legal_action(
            &mut state_one,
            &mut undo_one,
            0,
            &LegalAction::ActivateUnit {
                unit_instance_id: unit_inst.clone(),
                ability_index: 1,
            },
            epoch,
        )
        .unwrap();
        assert!(state_one.players[0].pending.active.is_none());
        assert!(state_one.players[0].faction_tokens.is_empty());
        assert!(undo_one.can_undo());

        let enemy_0 = state_one.combat.as_ref().unwrap().enemies[0].instance_id.clone();
        let epoch = state_one.action_epoch;
        apply_legal_action(
            &mut state_one,
            &mut undo_one,
            0,
            &LegalAction::DeclareBlock {
                enemy_instance_id: enemy_0,
                attack_index: 0,
            },
            epoch,
        )
        .unwrap();
        assert!(state_one.players[0].faction_tokens.is_empty());
        assert!(undo_one.can_undo());

        let epoch = state_one.action_epoch;
        let end_res =
            apply_legal_action(&mut state_one, &mut undo_one, 0, &LegalAction::EndCombatPhase, epoch)
                .unwrap();
        assert!(state_one.combat.is_none());
        assert!(state_one.completed_combat.as_ref().unwrap().victory);
        assert_eq!(state_one.completed_combat.as_ref().unwrap().enemies_defeated, 1);
        assert_eq!(state_one.players[0].faction_tokens.len(), 1);
        assert!(end_res.events.iter().any(|e| matches!(
            e,
            GameEvent::FactionTokenDrawn { faction: Faction::Elementalist, .. }
        )));
        assert!(
            !undo_one.can_undo(),
            "Defeating blocked target from Delphana Masters must checkpoint undo"
        );

        // 2 eligible enemies -> ActivateUnit sets pending SelectCombatEnemy -> ResolveChoice
        // targets enemy 0 without drawing; blocking + EndCombatPhase reveals token & clears Undo.
        let mut state_two =
            setup_delphana_block(17, &[ENEMY_CENTAUR_OUTRIDERS, ENEMY_GIBBERING_GHOULS]);
        let mut undo_two = UndoStack::new();
        undo_two.save(&state_two);
        assert!(undo_two.can_undo());

        let epoch = state_two.action_epoch;
        apply_legal_action(
            &mut state_two,
            &mut undo_two,
            0,
            &LegalAction::ActivateUnit {
                unit_instance_id: unit_inst.clone(),
                ability_index: 1,
            },
            epoch,
        )
        .unwrap();
        assert!(matches!(
            state_two.players[0].pending.active,
            Some(ActivePending::SelectCombatEnemy { .. })
        ));
        assert!(state_two.players[0].faction_tokens.is_empty());
        assert!(undo_two.can_undo());

        let epoch = state_two.action_epoch;
        apply_legal_action(
            &mut state_two,
            &mut undo_two,
            0,
            &LegalAction::ResolveChoice { choice_index: 0 },
            epoch,
        )
        .unwrap();
        assert!(state_two.players[0].pending.active.is_none());
        assert!(
            state_two.players[0].faction_tokens.is_empty(),
            "Target selection sets DefeatIfBlocked without drawing a token yet"
        );
        assert!(undo_two.can_undo());

        let enemy_0 = state_two.combat.as_ref().unwrap().enemies[0].instance_id.clone();
        let epoch = state_two.action_epoch;
        apply_legal_action(
            &mut state_two,
            &mut undo_two,
            0,
            &LegalAction::DeclareBlock {
                enemy_instance_id: enemy_0,
                attack_index: 0,
            },
            epoch,
        )
        .unwrap();
        let epoch = state_two.action_epoch;
        let end_res =
            apply_legal_action(&mut state_two, &mut undo_two, 0, &LegalAction::EndCombatPhase, epoch)
                .unwrap();
        assert!(state_two.combat.as_ref().unwrap().enemies[0].is_defeated);
        assert_eq!(state_two.players[0].faction_tokens.len(), 1);
        assert!(end_res.events.iter().any(|e| matches!(
            e,
            GameEvent::FactionTokenDrawn { faction: Faction::Elementalist, .. }
        )));
        assert!(
            !undo_two.can_undo(),
            "Defeating blocked pending target from Delphana Masters must checkpoint undo"
        );
    }

    // Path D: DiscardFactionTokenForBonus is reversible via Undo!
    {
        let mut state = setup_sot_playing_game(14, vec![CARD_MARCH]);
        let mut undo = UndoStack::new();
        state.players[0].faction_tokens.push(OwnedFactionToken {
            token_id: ice_shard.clone(),
            acquired_this_turn: false,
        });
        state.players[0].flags.insert(PlayerFlags::IS_INTERACTING);

        let fame_before = state.players[0].fame;
        let epoch = state.action_epoch;
        apply_legal_action(
            &mut state,
            &mut undo,
            0,
            &LegalAction::DiscardFactionTokenForBonus {
                token_id: ice_shard.clone(),
                bonus: FactionTokenDiscardBonus::Fame,
            },
            epoch,
        )
        .unwrap();
        assert_eq!(state.players[0].fame, fame_before + FACTION_TOKEN_INTERACTION_FAME as i32);
        assert!(state.players[0].faction_tokens.is_empty());
        assert!(state.players[0].used_faction_tokens_this_turn.contains(&ice_shard));
        assert!(state.faction_tokens.elementalist_discard.contains(&ice_shard));

        let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
        assert!(legal.actions.contains(&LegalAction::Undo));

        let epoch = state.action_epoch;
        apply_legal_action(&mut state, &mut undo, 0, &LegalAction::Undo, epoch).unwrap();
        assert_eq!(state.players[0].fame, fame_before);
        assert_eq!(state.players[0].faction_tokens.len(), 1);
        assert_eq!(state.players[0].faction_tokens[0].token_id, ice_shard);
        assert!(state.players[0].used_faction_tokens_this_turn.is_empty());
        assert!(state.faction_tokens.elementalist_discard.is_empty());
    }
}

// =============================================================================
// Edge Case 3: Knocked Out, Coop Step 8, Minimum Turn Req, Scoring, & Client Wire
// =============================================================================

#[test]
fn knocked_out_player_can_discard_faction_token_without_satisfying_minimum_turn_req() {
    let mut state = setup_sot_playing_game(20, vec![CARD_WOUND]);
    let mut undo = UndoStack::new();
    let vial = FactionTokenId::from(VIAL_OF_TOXIN);

    state.players[0].faction_tokens.push(OwnedFactionToken {
        token_id: vial.clone(),
        acquired_this_turn: false,
    });
    state.players[0]
        .flags
        .insert(PlayerFlags::KNOCKED_OUT | PlayerFlags::IS_INTERACTING);

    // Even with KNOCKED_OUT and an all-wound hand, interaction discard is enumerated & executable.
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(legal.actions.contains(&LegalAction::DiscardFactionTokenForBonus {
        token_id: vial.clone(),
        bonus: FactionTokenDiscardBonus::Fame,
    }));
    assert!(!legal.actions.contains(&LegalAction::EndTurn));

    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::DiscardFactionTokenForBonus {
            token_id: vial,
            bonus: FactionTokenDiscardBonus::Fame,
        },
        epoch,
    )
    .unwrap();

    assert_eq!(state.players[0].fame, FACTION_TOKEN_INTERACTION_FAME as i32);
    assert!(!state.players[0].flags.intersects(
        PlayerFlags::HAS_TAKEN_ACTION_THIS_TURN
            | PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN
            | PlayerFlags::DISCARDED_CARD_THIS_TURN
    ));
    let legal_after = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(
        !legal_after.actions.contains(&LegalAction::EndTurn),
        "Free faction token discard must NOT satisfy EndTurn minimum turn requirement"
    );
}

#[test]
fn cooperative_assault_invitee_clears_acquired_this_turn_after_step8_window() {
    let mut config = mk_data::scenarios::full_conquest_2p();
    config.enabled_expansions = vec![ExpansionId::ShadesOfTezla];
    let mut state = crate::setup::create_multiplayer_game(
        99,
        &[Hero::Arythea, Hero::Tovak],
        config,
        mk_data::scenarios::SCENARIO_FULL_CONQUEST_2P,
    );
    state.round_phase = RoundPhase::PlayerTurns;
    let p0_id = state.players[0].id.clone();
    let p1_id = state.players[1].id.clone();

    let city_coord = HexCoord::new(1, 0);
    state.map.hexes.insert(
        city_coord.key(),
        HexState {
            coord: city_coord,
            terrain: Terrain::Plains,
            tile_id: TileId::Core6BlueCity,
            site: Some(Site {
                site_type: SiteType::City,
                owner: None,
                is_conquered: false,
                is_burned: false,
                is_secret: false,
                city_color: Some(BasicManaColor::Blue),
                mine_color: None,
                deep_mine_colors: None,
            }),
            rampaging_enemies: ArrayVec::new(),
            enemies: ArrayVec::from_iter([
                HexEnemy {
                    token_id: EnemyTokenId::from(format_enemy_token_id(ENEMY_CENTAUR_OUTRIDERS, 1)),
                    color: EnemyColor::Green,
                    is_revealed: true,
                },
                HexEnemy {
                    token_id: EnemyTokenId::from(format_enemy_token_id(ENEMY_PROWLERS, 1)),
                    color: EnemyColor::Green,
                    is_revealed: true,
                },
            ]),
            ruins_token: None,
            shield_tokens: Vec::new(),
        },
    );

    let mut assignments = std::collections::BTreeMap::new();
    assignments.insert(p0_id.as_str().to_string(), vec![TEST_ENEMY_INSTANCE_1.to_string()]);
    assignments.insert(p1_id.as_str().to_string(), vec![TEST_ENEMY_INSTANCE_0.to_string()]);

    let entries = vec![
        crate::combat::CombatEnemyEntry::map_token(
            city_coord,
            EnemyTokenId::from(format_enemy_token_id(ENEMY_CENTAUR_OUTRIDERS, 1)),
            true,
        ),
        crate::combat::CombatEnemyEntry::map_token(
            city_coord,
            EnemyTokenId::from(format_enemy_token_id(ENEMY_PROWLERS, 1)),
            true,
        ),
    ];
    crate::combat::execute_enter_combat_entries(
        &mut state,
        0,
        &entries,
        true,
        Some(city_coord),
        crate::combat::EnterCombatOptions {
            combat_context: CombatContext::CooperativeAssault,
            assault_origin: Some(HexCoord::new(0, 0)),
            enemy_assignments: Some(assignments),
            city_color: Some(BasicManaColor::Blue),
            ..Default::default()
        },
    )
    .unwrap();

    // P1 (invitee) defeats the Elementalist enemy, P0 (proposer) defeats Crossbowmen.
    crate::combat::settle_defeated_enemies(&mut state, 1, &[0]).unwrap();
    crate::combat::settle_defeated_enemies(&mut state, 0, &[1]).unwrap();
    assert_eq!(state.players[1].faction_tokens.len(), 1);
    assert!(state.players[1].faction_tokens[0].acquired_this_turn);

    // End combat and run Step 8 participant EndTurn sequence.
    super::combat_end::end_combat(&mut state, 0);
    assert!(state.pending_cooperative_assault_end_turn.is_some());

    let mut undo = UndoStack::new();
    // Proposer (P0) finishes Step 8 window.
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndTurn, epoch).unwrap();
    assert_eq!(
        state
            .pending_cooperative_assault_end_turn
            .as_ref()
            .map(|s| s.participant_order.as_slice()),
        Some([p1_id].as_slice())
    );
    assert!(
        state.players[1].faction_tokens[0].acquired_this_turn,
        "Invitee's token stays acquired_this_turn during their Step 8 window"
    );

    // Invitee (P1) finishes Step 8 window -> reset_player_turn_inner clears acquired_this_turn.
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 1, &LegalAction::EndTurn, epoch).unwrap();
    assert!(state.pending_cooperative_assault_end_turn.is_none());
    assert!(
        !state.players[1].faction_tokens[0].acquired_this_turn,
        "Invitee's token must become usable after their Step 8 EndTurn"
    );
}

#[test]
fn unused_faction_tokens_score_plus_one_fame_without_mutating_player_fame() {
    let mut config = mk_data::scenarios::full_conquest_2p();
    config.enabled_expansions = vec![ExpansionId::ShadesOfTezla];
    config.scoring_config = Some(ScenarioScoringConfig {
        base_score_mode: BaseScoreMode::IndividualFame,
        achievements: AchievementsConfig {
            enabled: false,
            mode: AchievementMode::Solo,
            overrides: std::collections::BTreeMap::new(),
        },
        modules: vec![],
    });
    let mut state = crate::setup::create_multiplayer_game(
        10,
        &[Hero::Arythea, Hero::Tovak],
        config,
        mk_data::scenarios::SCENARIO_FULL_CONQUEST_2P,
    );
    state.players[0].fame = 12;
    state.players[1].fame = 10;
    state.players[0].faction_tokens.push(OwnedFactionToken {
        token_id: FactionTokenId::from(FIRE_GEM),
        acquired_this_turn: false,
    });
    state.players[0].faction_tokens.push(OwnedFactionToken {
        token_id: FactionTokenId::from(ICE_SHARD),
        acquired_this_turn: true,
    });
    state.players[1].faction_tokens.push(OwnedFactionToken {
        token_id: FactionTokenId::from(VIAL_OF_TOXIN),
        acquired_this_turn: false,
    });

    // IndividualFame: P0 = 12 + 2 = 14, P1 = 10 + 1 = 11.
    let indiv = crate::scoring::calculate_final_scores(&state);
    assert_eq!(indiv.player_results[0].base_score, 14);
    assert_eq!(indiv.player_results[1].base_score, 11);
    assert_eq!(state.players[0].fame, 12, "calculate_final_scores must not mutate player.fame");

    // LowestFame: min(14, 11) = 11 for both players.
    state.scenario_config.scoring_config.as_mut().unwrap().base_score_mode =
        BaseScoreMode::LowestFame;
    let lowest = crate::scoring::calculate_final_scores(&state);
    assert_eq!(lowest.player_results[0].base_score, 11);
    assert_eq!(lowest.player_results[1].base_score, 11);

    // ClientPlayer::faction_tokens exposes face-up tokens for both self and other players.
    let p0_id = state.players[0].id.clone();
    let client_view = crate::client_state::to_client_state(&state, &p0_id);
    assert_eq!(client_view.players[0].faction_tokens.len(), 2);
    assert_eq!(client_view.players[1].faction_tokens.len(), 1);
    assert_eq!(
        client_view.players[1].faction_tokens[0].token_id,
        FactionTokenId::from(VIAL_OF_TOXIN)
    );
}

// =============================================================================
// Edge Case 4: Non-Shades of Tezla Isolation & Unimplemented UseFactionToken
// =============================================================================

#[test]
fn non_shades_of_tezla_game_has_empty_piles_preserves_rng_and_awards_no_tokens() {
    let base = create_solo_game(42, Hero::Arythea);
    assert!(base.faction_tokens.elementalist_draw.is_empty());
    assert!(base.faction_tokens.elementalist_discard.is_empty());
    assert!(base.faction_tokens.dark_crusaders_draw.is_empty());
    assert!(base.faction_tokens.dark_crusaders_discard.is_empty());

    // Confirm create_faction_token_piles consumes RNG while base setup did not.
    let mut sot = crate::setup::create_solo_game_with_scenario(
        42,
        Hero::Arythea,
        shades_of_tezla_config(),
        SCENARIO_FIRST_RECONNAISSANCE,
    );
    assert_eq!(sot.faction_tokens.elementalist_draw.len(), 12);
    assert_eq!(sot.faction_tokens.dark_crusaders_draw.len(), 12);

    // Verify exact RNG parity: advancing base.rng by create_faction_token_piles yields sot.rng!
    let mut expected_rng = base.rng;
    let _ = create_faction_token_piles(&mut expected_rng);
    assert_eq!(sot.rng, expected_rng);

    // Even if a Shades of Tezla enemy is defeated in a non-SoT game, zero faction tokens are drawn.
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    let mut undo = UndoStack::new();
    enter_combat_with(&mut state, 0, &[ENEMY_FIRE_ELEMENTAL]);
    {
        let combat = state.combat.as_mut().unwrap();
        combat.phase = CombatPhase::Attack;
        combat.declared_attack_targets = Some(vec![combat.enemies[0].instance_id.clone()]);
        combat.declared_attack_type = Some(CombatType::Melee);
    }
    state.players[0].combat_accumulator = Default::default();
    state.players[0].combat_accumulator.attack.normal = 10;
    state.players[0].combat_accumulator.attack.normal_elements.physical = 10;
    undo.save(&state);

    let epoch = state.action_epoch;
    let res = apply_legal_action(&mut state, &mut undo, 0, &LegalAction::ResolveAttack, epoch)
        .unwrap();
    assert!(state.players[0].faction_tokens.is_empty());
    assert!(!res
        .events
        .iter()
        .any(|e| matches!(e, GameEvent::FactionTokenDrawn { .. })));
    assert!(
        undo.can_undo(),
        "Non-SoT defeat draws no hidden faction token so undo stays intact"
    );

    // Also verify UseFactionToken is never enumerated in #526 and fails cleanly if forced.
    sot.round_phase = RoundPhase::PlayerTurns;
    sot.players[0].faction_tokens.push(OwnedFactionToken {
        token_id: FactionTokenId::from(FIRE_GEM),
        acquired_this_turn: false,
    });
    let sot_legal = enumerate_legal_actions(&sot, 0);
    assert!(!sot_legal
        .actions
        .iter()
        .any(|a| matches!(a, LegalAction::UseFactionToken { .. })));
    let use_epoch = sot.action_epoch;
    assert!(apply_legal_action(
        &mut sot,
        &mut undo,
        0,
        &LegalAction::UseFactionToken {
            token_id: FactionTokenId::from(FIRE_GEM),
        },
        use_epoch,
    )
    .is_err());
    assert_eq!(sot.players[0].faction_tokens.len(), 1);
}

#[test]
fn interaction_discard_gating_rejects_combat_resting_and_non_interacting() {
    let mut state = setup_sot_playing_game(55, vec![CARD_MARCH]);
    let mut undo = UndoStack::new();
    let fire_gem = FactionTokenId::from(FIRE_GEM);
    state.players[0].faction_tokens.push(OwnedFactionToken {
        token_id: fire_gem.clone(),
        acquired_this_turn: false,
    });

    // Not interacting -> blocked.
    assert!(!crate::faction_tokens::can_discard_faction_token_for_bonus(
        &state, 0, &fire_gem
    ));
    let discard_epoch = state.action_epoch;
    assert!(apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::DiscardFactionTokenForBonus {
            token_id: fire_gem.clone(),
            bonus: FactionTokenDiscardBonus::Fame,
        },
        discard_epoch,
    )
    .is_err());

    // Resting -> blocked even if IS_INTERACTING is set.
    state.players[0]
        .flags
        .insert(PlayerFlags::IS_INTERACTING | PlayerFlags::IS_RESTING);
    assert!(!crate::faction_tokens::can_discard_faction_token_for_bonus(
        &state, 0, &fire_gem
    ));
    state.players[0].flags.remove(PlayerFlags::IS_RESTING);

    // Has rested this turn -> blocked.
    state.players[0].flags.insert(PlayerFlags::HAS_RESTED_THIS_TURN);
    assert!(!crate::faction_tokens::can_discard_faction_token_for_bonus(
        &state, 0, &fire_gem
    ));
    state.players[0].flags.remove(PlayerFlags::HAS_RESTED_THIS_TURN);

    // In combat -> blocked.
    enter_combat_with(&mut state, 0, &[ENEMY_AIR_ELEMENTAL]);
    assert!(!crate::faction_tokens::can_discard_faction_token_for_bonus(
        &state, 0, &fire_gem
    ));
    let combat_legal = enumerate_legal_actions(&state, 0);
    assert!(!combat_legal
        .actions
        .iter()
        .any(|a| matches!(a, LegalAction::DiscardFactionTokenForBonus { .. })));
}

// =============================================================================
// Just Fame Variant (#528)
// =============================================================================

fn just_fame_sot_config(scenario_id: &str) -> ScenarioConfig {
    let mut config = mk_data::scenarios::get_scenario(scenario_id).unwrap();
    config.enabled_expansions = vec![ExpansionId::ShadesOfTezla];
    config.just_fame_variant = true;
    config
}

#[test]
fn just_fame_setup_leaves_piles_empty_and_preserves_rng_solo_and_multiplayer() {
    use mk_data::scenarios::{
        SCENARIO_BLITZ_CONQUEST_2P, SCENARIO_FULL_CONQUEST_2P, SCENARIO_SOLO_CONQUEST,
    };

    for scenario_id in [SCENARIO_FIRST_RECONNAISSANCE, SCENARIO_SOLO_CONQUEST] {
        let base_cfg = mk_data::scenarios::get_scenario(scenario_id).unwrap();
        let base = crate::setup::create_solo_game_with_scenario(
            42,
            Hero::Arythea,
            base_cfg,
            scenario_id,
        );
        let jf_cfg = just_fame_sot_config(scenario_id);
        assert!(crate::setup::is_just_fame_active(&jf_cfg));
        assert!(!crate::setup::are_faction_tokens_enabled(&jf_cfg));
        let jf = crate::setup::create_solo_game_with_scenario(
            42,
            Hero::Arythea,
            jf_cfg,
            scenario_id,
        );
        assert!(jf.faction_tokens.elementalist_draw.is_empty());
        assert!(jf.faction_tokens.elementalist_discard.is_empty());
        assert!(jf.faction_tokens.dark_crusaders_draw.is_empty());
        assert!(jf.faction_tokens.dark_crusaders_discard.is_empty());
        assert_eq!(jf.rng, base.rng, "{scenario_id}: Just Fame must not perturb setup RNG");
    }

    let heroes = [Hero::Arythea, Hero::Tovak];
    for scenario_id in [SCENARIO_FULL_CONQUEST_2P, SCENARIO_BLITZ_CONQUEST_2P] {
        let base_cfg = mk_data::scenarios::get_scenario(scenario_id).unwrap();
        let base = crate::setup::create_multiplayer_game(42, &heroes, base_cfg, scenario_id);
        let jf_cfg = just_fame_sot_config(scenario_id);
        let jf = crate::setup::create_multiplayer_game(42, &heroes, jf_cfg, scenario_id);
        assert!(jf.faction_tokens.elementalist_draw.is_empty());
        assert!(jf.faction_tokens.elementalist_discard.is_empty());
        assert!(jf.faction_tokens.dark_crusaders_draw.is_empty());
        assert!(jf.faction_tokens.dark_crusaders_discard.is_empty());
        assert_eq!(jf.rng, base.rng, "{scenario_id}: Just Fame must not perturb setup RNG");
    }
}

#[test]
fn just_fame_multi_defeat_grants_plus_one_per_faction_enemy_keeps_undo_and_matches_events() {
    let mut state = crate::setup::create_solo_game_with_scenario(
        77,
        Hero::Arythea,
        just_fame_sot_config(SCENARIO_FIRST_RECONNAISSANCE),
        SCENARIO_FIRST_RECONNAISSANCE,
    );
    state.round_phase = RoundPhase::PlayerTurns;
    state.players[0].hand = vec![CardId::from(CARD_MARCH)];
    let mut undo = UndoStack::new();

    enter_combat_with(
        &mut state,
        0,
        &[ENEMY_CENTAUR_OUTRIDERS, ENEMY_VAMPIRE, ENEMY_PROWLERS],
    );
    let centaur_fame = mk_data::enemies::get_enemy(ENEMY_CENTAUR_OUTRIDERS).unwrap().fame;
    let vampire_fame = mk_data::enemies::get_enemy(ENEMY_VAMPIRE).unwrap().fame;
    let prowlers_fame = mk_data::enemies::get_enemy(ENEMY_PROWLERS).unwrap().fame;
    let expected_total = centaur_fame + vampire_fame + prowlers_fame + 2;

    {
        let combat = state.combat.as_mut().unwrap();
        combat.phase = CombatPhase::Attack;
        combat.declared_attack_targets = Some(
            combat
                .enemies
                .iter()
                .map(|e| e.instance_id.clone())
                .collect(),
        );
        combat.declared_attack_type = Some(CombatType::Melee);
    }
    state.players[0].combat_accumulator = Default::default();
    state.players[0].combat_accumulator.attack.normal = 30;
    state.players[0].combat_accumulator.attack.normal_elements.physical = 30;
    let pre_fame = state.players[0].fame;
    undo.save(&state);

    let epoch = state.action_epoch;
    let res = apply_legal_action(&mut state, &mut undo, 0, &LegalAction::ResolveAttack, epoch)
        .unwrap();

    assert_eq!(state.players[0].fame - pre_fame, expected_total as i32);
    assert!(state.players[0].faction_tokens.is_empty());
    assert!(!res
        .events
        .iter()
        .any(|e| matches!(e, GameEvent::FactionTokenDrawn { .. })));

    let mut defeated_fames: Vec<(&str, Option<u32>)> = res
        .events
        .iter()
        .filter_map(|e| match e {
            GameEvent::EnemyDefeated {
                enemy_id,
                fame_gained,
                ..
            } => Some((enemy_id.as_str(), *fame_gained)),
            _ => None,
        })
        .collect();
    defeated_fames.sort_unstable();
    assert_eq!(
        defeated_fames,
        vec![
            (ENEMY_CENTAUR_OUTRIDERS, Some(centaur_fame + 1)),
            (ENEMY_PROWLERS, Some(prowlers_fame)),
            (ENEMY_VAMPIRE, Some(vampire_fame + 1)),
        ]
    );

    assert!(
        undo.can_undo(),
        "Just Fame defeats draw no hidden token so Undo must stay enabled"
    );
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(legal.actions.contains(&LegalAction::Undo));
    assert!(!legal
        .actions
        .iter()
        .any(|a| matches!(a, LegalAction::UseFactionToken { .. } | LegalAction::DiscardFactionTokenForBonus { .. })));

    // Verify end-game scoring adds 0 unused-token fame under Just Fame.
    let mut scoring_cfg = state.scenario_config.clone();
    scoring_cfg.scoring_config = Some(ScenarioScoringConfig {
        base_score_mode: BaseScoreMode::IndividualFame,
        achievements: AchievementsConfig {
            enabled: false,
            mode: AchievementMode::Solo,
            overrides: BTreeMap::new(),
        },
        modules: Vec::new(),
    });
    state.scenario_config = scoring_cfg;
    let scores = crate::scoring::calculate_final_scores(&state);
    assert_eq!(scores.player_results[0].base_score, state.players[0].fame as i32);
}

#[test]
fn just_fame_summoned_faction_enemy_and_defeat_if_blocked_and_select_enemy() {
    // 1. Summoned faction enemy with SummonedReturned (summoned_by_instance_id == None)
    // grants 0 fame and 0 Just Fame bonus via ResolveAttack, verifying event_synthesis uses is_summoned().
    let mut state = crate::setup::create_solo_game_with_scenario(
        78,
        Hero::Arythea,
        just_fame_sot_config(SCENARIO_FIRST_RECONNAISSANCE),
        SCENARIO_FIRST_RECONNAISSANCE,
    );
    state.round_phase = RoundPhase::PlayerTurns;
    let mut undo = UndoStack::new();
    enter_combat_with(&mut state, 0, &[ENEMY_FIRE_ELEMENTAL]);
    {
        let combat = state.combat.as_mut().unwrap();
        combat.phase = CombatPhase::Attack;
        combat.enemies[0].summoned_by_instance_id = None;
        combat.enemies[0].origin = CombatEnemyOrigin::SummonedReturned;
        combat.declared_attack_targets = Some(vec![combat.enemies[0].instance_id.clone()]);
        combat.declared_attack_type = Some(CombatType::Melee);
    }
    state.players[0].combat_accumulator = Default::default();
    state.players[0].combat_accumulator.attack.normal = 20;
    state.players[0].combat_accumulator.attack.normal_elements.physical = 20;
    let pre_fame = state.players[0].fame;
    undo.save(&state);
    let epoch = state.action_epoch;
    let res = apply_legal_action(&mut state, &mut undo, 0, &LegalAction::ResolveAttack, epoch)
        .unwrap();
    assert_eq!(state.players[0].fame, pre_fame);
    assert!(res.events.iter().any(|e| matches!(
        e,
        GameEvent::EnemyDefeated {
            fame_gained: Some(0),
            ..
        }
    )));
    assert!(undo.can_undo());

    // 2. DefeatIfBlocked via EndCombatPhase grants def.fame + 1 and preserves undo.
    let mut block_state = crate::setup::create_solo_game_with_scenario(
        79,
        Hero::Arythea,
        just_fame_sot_config(SCENARIO_FIRST_RECONNAISSANCE),
        SCENARIO_FIRST_RECONNAISSANCE,
    );
    block_state.round_phase = RoundPhase::PlayerTurns;
    let mut block_undo = UndoStack::new();
    enter_combat_with(&mut block_state, 0, &[ENEMY_SKELETAL_WARRIORS, ENEMY_PROWLERS]);
    let skel_fame = mk_data::enemies::get_enemy(ENEMY_SKELETAL_WARRIORS).unwrap().fame;
    {
        let combat = block_state.combat.as_mut().unwrap();
        combat.phase = CombatPhase::Block;
        combat.enemies[0].attacks_blocked[0] = true;
        combat.enemies[0].is_blocked = true;
    }
    let player_id = block_state.players[0].id.clone();
    block_state
        .active_modifiers
        .push(mk_types::modifier::ActiveModifier {
            id: mk_types::ids::ModifierId::from(TEST_MOD_DEFEAT_IF_BLOCKED),
            source: ModifierSource::Card {
                card_id: CardId::from(CARD_MARCH),
                player_id: player_id.clone(),
            },
            duration: ModifierDuration::Combat,
            scope: ModifierScope::OneEnemy {
                enemy_id: TEST_ENEMY_INSTANCE_0.to_string(),
            },
            effect: ModifierEffect::DefeatIfBlocked,
            created_at_round: block_state.round,
            created_by_player_id: player_id,
        });
    let pre_block_fame = block_state.players[0].fame;
    block_undo.save(&block_state);
    let block_epoch = block_state.action_epoch;
    let block_res = apply_legal_action(
        &mut block_state,
        &mut block_undo,
        0,
        &LegalAction::EndCombatPhase,
        block_epoch,
    )
    .unwrap();
    assert_eq!(block_state.players[0].fame - pre_block_fame, (skel_fame + 1) as i32);
    assert!(block_state.players[0].faction_tokens.is_empty());
    assert!(block_undo.can_undo());
    assert!(block_res.events.iter().any(|e| matches!(
        e,
        GameEvent::EnemyDefeated {
            enemy_id,
            fame_gained,
            ..
        } if enemy_id.as_str() == ENEMY_SKELETAL_WARRIORS && *fame_gained == Some(skel_fame + 1)
    )));
    // 3. SelectCombatEnemy (template.defeat) with a 2nd surviving enemy grants def.fame + 1 and preserves undo.
    let mut sel_state = crate::setup::create_solo_game_with_scenario(
        80,
        Hero::Arythea,
        just_fame_sot_config(SCENARIO_FIRST_RECONNAISSANCE),
        SCENARIO_FIRST_RECONNAISSANCE,
    );
    sel_state.round_phase = RoundPhase::PlayerTurns;
    let mut sel_undo = UndoStack::new();
    enter_combat_with(&mut sel_state, 0, &[ENEMY_AIR_ELEMENTAL, ENEMY_PROWLERS]);
    let air_fame = mk_data::enemies::get_enemy(ENEMY_AIR_ELEMENTAL).unwrap().fame;
    sel_state.players[0].pending.active = Some(mk_types::pending::ActivePending::SelectCombatEnemy {
        eligible_enemy_ids: vec![TEST_ENEMY_INSTANCE_0.to_string()],
        template: mk_types::pending::SelectEnemyTemplate {
            defeat: true,
            ..Default::default()
        },
        unit_instance_id: Some(UnitInstanceId::from(TEST_UNIT_INSTANCE_0)),
        card_id: None,
        unit_mana_cost: None,
        continuation: Vec::new(),
    });
    let pre_sel_fame = sel_state.players[0].fame;
    sel_undo.save(&sel_state);
    let sel_epoch = sel_state.action_epoch;
    let sel_res = apply_legal_action(
        &mut sel_state,
        &mut sel_undo,
        0,
        &LegalAction::ResolveChoice { choice_index: 0 },
        sel_epoch,
    )
    .unwrap();
    assert_eq!(sel_state.players[0].fame - pre_sel_fame, (air_fame + 1) as i32);
    assert!(sel_state.players[0].faction_tokens.is_empty());
    assert!(sel_undo.can_undo());
    assert!(sel_res.events.iter().any(|e| matches!(
        e,
        GameEvent::EnemyDefeated {
            enemy_id,
            fame_gained,
            ..
        } if enemy_id.as_str() == ENEMY_AIR_ELEMENTAL && *fame_gained == Some(air_fame + 1)
    )));
}

#[test]
fn just_fame_without_shades_of_tezla_awards_no_bonus_fame() {
    let mut cfg = mk_data::scenarios::first_reconnaissance();
    cfg.just_fame_variant = true;
    assert!(!crate::setup::is_just_fame_active(&cfg));
    assert!(!crate::setup::are_faction_tokens_enabled(&cfg));

    let mut state = crate::setup::create_solo_game_with_scenario(
        81,
        Hero::Arythea,
        cfg,
        SCENARIO_FIRST_RECONNAISSANCE,
    );
    state.round_phase = RoundPhase::PlayerTurns;
    let mut undo = UndoStack::new();
    enter_combat_with(&mut state, 0, &[ENEMY_VAMPIRE]);
    let vampire_fame = mk_data::enemies::get_enemy(ENEMY_VAMPIRE).unwrap().fame;
    {
        let combat = state.combat.as_mut().unwrap();
        combat.phase = CombatPhase::Attack;
        combat.declared_attack_targets = Some(vec![combat.enemies[0].instance_id.clone()]);
        combat.declared_attack_type = Some(CombatType::Melee);
    }
    state.players[0].combat_accumulator = Default::default();
    state.players[0].combat_accumulator.attack.normal = 20;
    state.players[0].combat_accumulator.attack.normal_elements.physical = 20;
    let pre_fame = state.players[0].fame;
    let epoch = state.action_epoch;
    let res = apply_legal_action(&mut state, &mut undo, 0, &LegalAction::ResolveAttack, epoch)
        .unwrap();
    assert_eq!(state.players[0].fame - pre_fame, vampire_fame as i32);
    assert!(state.players[0].faction_tokens.is_empty());
    assert!(res.events.iter().any(|e| matches!(
        e,
        GameEvent::EnemyDefeated {
            enemy_id,
            fame_gained,
            ..
        } if enemy_id.as_str() == ENEMY_VAMPIRE && *fame_gained == Some(vampire_fame)
    )));
}

#[test]
fn just_fame_keep_conquest_halving_includes_bonus_fame() {
    use mk_data::scenarios::SCENARIO_FULL_CONQUEST_2P;

    let mut state = crate::setup::create_multiplayer_game(
        82,
        &[Hero::Arythea, Hero::Tovak],
        just_fame_sot_config(SCENARIO_FULL_CONQUEST_2P),
        SCENARIO_FULL_CONQUEST_2P,
    );
    state.round_phase = RoundPhase::PlayerTurns;
    let mut undo = UndoStack::new();

    // Two required faction garrison enemies + one non-required rampaging enemy.
    enter_combat_with(
        &mut state,
        0,
        &[ENEMY_CENTAUR_OUTRIDERS, ENEMY_SKELETAL_WARRIORS, ENEMY_PROWLERS],
    );
    let centaur_jf = mk_data::enemies::get_enemy(ENEMY_CENTAUR_OUTRIDERS).unwrap().fame + 1;
    let skel_jf = mk_data::enemies::get_enemy(ENEMY_SKELETAL_WARRIORS).unwrap().fame + 1;
    let prowlers_fame = mk_data::enemies::get_enemy(ENEMY_PROWLERS).unwrap().fame;
    let expected_garrison = centaur_jf + skel_jf;
    let expected_final_delta =
        expected_garrison.div_ceil(2) + prowlers_fame;

    {
        let combat = state.combat.as_mut().unwrap();
        combat.combat_context = CombatContext::OtherPlayerFortifiedSite;
        combat.enemies[0].is_required_for_conquest = true;
        combat.enemies[1].is_required_for_conquest = true;
        combat.enemies[2].is_required_for_conquest = false;
        combat.phase = CombatPhase::Attack;
        combat.declared_attack_targets = Some(
            combat
                .enemies
                .iter()
                .map(|e| e.instance_id.clone())
                .collect(),
        );
        combat.declared_attack_type = Some(CombatType::Melee);
    }
    state.players[0].combat_accumulator = Default::default();
    state.players[0].combat_accumulator.attack.normal = 30;
    state.players[0].combat_accumulator.attack.normal_elements.physical = 30;
    let pre_fame = state.players[0].fame;

    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::ResolveAttack, epoch).unwrap();
    assert_eq!(
        state.players[0].fame - pre_fame,
        (expected_garrison + prowlers_fame) as i32
    );

    let end_epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndCombatPhase, end_epoch).unwrap();
    assert!(state.combat.is_none());
    assert_eq!(
        state.players[0].fame - pre_fame,
        expected_final_delta as i32,
        "OtherPlayerKeep conquest halving must include Just Fame +1 bonus on required faction garrison"
    );
}
