//! Volkare's turn stays interrupted until the defender's last decision (#489).
use super::*;
use crate::legal_actions::{active_player_id, enumerate_legal_actions, interactive_player_id};
use crate::mana::source_dice_allowance;
use crate::volkare::{initiate_volkare_attack, spawn_volkare, VolkareAttackOptions};
use mk_data::cards::{
    CARD_MANA_DRAW, CARD_SPACE_BENDING, CARD_SWIFTNESS, CARD_TRANQUILITY, CARD_WOUND,
};
use mk_data::enemies::ENEMY_PROWLERS;
use mk_data::enemy_piles::format_enemy_token_id;
use mk_data::skills::{SKILL_ARYTHEA_BURNING_POWER, SKILL_BRAEVALAR_THUNDERSTORM};
use mk_data::tactics::{TACTIC_MANA_STEAL, TACTIC_THE_RIGHT_MOMENT};
use mk_types::hex::{HexCoord, HexEdge};
use mk_types::legal_action::VolkareAttackDecision::{
    self, FaceVolkareFullTurn, FaceVolkareLimited, Flee,
};

const DEFENDER: HexCoord = HexCoord::new(0, 0);
const GENERAL: HexCoord = HexCoord::new(1, 0);

fn prowlers(copy: u32) -> HexEnemy {
    HexEnemy {
        token_id: EnemyTokenId::from(format_enemy_token_id(ENEMY_PROWLERS, copy)),
        color: EnemyColor::Green,
        is_revealed: true,
    }
}

fn attack_game() -> (GameState, UndoStack) {
    let (mut state, undo) = setup_two_player_with_skill(Hero::Arythea, SKILL_ARYTHEA_BURNING_POWER);
    state.players[0].position = Some(DEFENDER);
    state.players[0].hand = vec![CardId::from(CARD_SWIFTNESS)];
    state.source.dice[0].color = ManaColor::White;
    state.source.dice[0].is_depleted = false;
    spawn_volkare(&mut state, Some(GENERAL), VolkareMovementMode::Moving);
    state.volkare.as_mut().unwrap().army =
        Some(VolkareArmyState { level: 4, tokens: vec![prowlers(1)] });
    // [defender, Volkare, other player] distinguishes resuming from the wrong slot.
    state.turn_order.swap(1, 2);
    state.current_player_index = 1;
    (state, undo)
}

fn place_site(state: &mut GameState, site_type: SiteType) {
    state.map.hexes.get_mut(&DEFENDER.key()).unwrap().site = Some(Site {
        site_type,
        owner: None,
        is_conquered: false,
        is_burned: false,
        is_secret: false,
        city_color: None,
        mine_color: (site_type == SiteType::Mine).then_some(BasicManaColor::Blue),
        deep_mine_colors: None,
    });
}

fn respond(state: &mut GameState, undo: &mut UndoStack, decision: VolkareAttackDecision) {
    let mut options =
        VolkareAttackOptions::standard(state, 0, VolkareFleeConsequence::None).unwrap();
    options.pre_rolled_die = Some(ManaColor::Red);
    initiate_volkare_attack(state, options).unwrap();
    assert_eq!(interactive_player_id(state), Some(&state.players[0].id));
    apply_enumerated(state, undo, |a| *a == LegalAction::ResolveVolkareAttack { decision });
    assert_eq!(state.turn_order[state.current_player_index as usize].as_str(), VOLKARE_ACTOR_ID);
    assert_eq!(active_player_id(state), Some(&state.players[0].id));
}

fn ranged_victory(state: &mut GameState, undo: &mut UndoStack) -> ApplyResult {
    apply_enumerated(
        state,
        undo,
        |a| matches!(a, LegalAction::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_SWIFTNESS),
    );
    apply_enumerated(state, undo, |a| matches!(a, LegalAction::SubsetSelect { index: 0 }));
    apply_enumerated(state, undo, |a| *a == LegalAction::ResolveAttack);
    apply_enumerated(state, undo, |a| *a == LegalAction::EndCombatPhase)
}

#[test]
fn volkare_attack_ignores_fortifications_walls_and_rampaging() {
    let (mut state, mut undo) = attack_game();
    place_site(&mut state, SiteType::Keep);
    state.map.walls.insert(HexEdge::new(DEFENDER, GENERAL));
    let adjacent = state.map.hexes.get_mut(&HexCoord::new(1, -1).key()).unwrap();
    adjacent.rampaging_enemies.push(RampagingEnemyType::OrcMarauder);
    adjacent.enemies.push(prowlers(2));
    respond(&mut state, &mut undo, FaceVolkareLimited);
    let combat = state.combat.as_ref().unwrap();
    assert_eq!(combat.combat_context, CombatContext::Volkare);
    assert_eq!(combat.combat_hex_coord, Some(DEFENDER));
    assert_eq!(combat.assault_origin, None);
    assert!(!combat.is_at_fortified_site && !combat.is_wall_fortified);
    assert!(combat.units_allowed && !combat.night_mana_rules);
    assert_eq!(combat.enemies.len(), 2);
    assert!(combat.enemies[0].is_volkare_troop());
    assert!(matches!(
        combat.enemies[1].origin,
        CombatEnemyOrigin::VolkarePersonal { die_color: ManaColor::Red }
    ));
}

#[test]
fn volkare_attack_flee_applies_consequence_and_advances_turn() {
    let (mut state, mut undo) = attack_game();
    state.players[0].pending.active = build_turn_start_tactic_pending(&state, 0, TACTIC_MANA_STEAL);
    state.players[0].reputation = -6;
    state.players[0].fame = 1;
    state.players[0].flags.insert(PlayerFlags::WOUND_IMMUNITY_ACTIVE);
    state.wound_pile_count = Some(4);
    let options = VolkareAttackOptions::standard(
        &state,
        0,
        VolkareFleeConsequence::Penalty { wounds_to_hand: 2, reputation_delta: -2, fame_delta: -3 },
    )
    .unwrap();
    initiate_volkare_attack(&mut state, options).unwrap();
    undo.save(&state);
    let result = apply_enumerated(&mut state, &mut undo, |a| {
        matches!(a, LegalAction::ResolveVolkareAttack { decision: Flee })
    });
    const RESPONSE: &str = "ResolveVolkareAttack";
    assert!(matches!(result.events.first(),
        Some(GameEvent::ActionTaken { player_id, action_type, detail: Some(label) })
        if *player_id == state.players[0].id && action_type == RESPONSE && label == "Flee"
    ));
    assert!(!undo.can_undo());
    assert_eq!(state.wound_pile_count, Some(2));
    let player = &state.players[0];
    assert!(player.flags.contains(PlayerFlags::WOUND_IMMUNITY_ACTIVE));
    assert_eq!(player.hand, [CARD_SWIFTNESS, CARD_WOUND, CARD_WOUND].map(CardId::from));
    assert_eq!((player.reputation, player.fame), (-7, 0));
    assert!(matches!(
        player.pending.active,
        Some(ActivePending::TacticDecision(PendingTacticDecision::ManaSteal))
    ));
    assert_eq!(
        state.last_volkare_attack_outcome,
        Some(VolkareAttackOutcome {
            target_player_idx: 0,
            fled: true,
            took_full_turn: false,
            combat_outcome: None,
        })
    );
    assert!(state.pending_volkare_attack.is_none() && state.combat.is_none());
    assert_eq!(interactive_player_id(&state), Some(&state.players[1].id));
}

#[test]
fn volkare_attack_already_flipped_player_has_no_full_turn_choice() {
    for can_flee in [true, false] {
        let (mut state, mut undo) = attack_game();
        state.players[0].flags.insert(PlayerFlags::ROUND_ORDER_TOKEN_FLIPPED);
        let mut options =
            VolkareAttackOptions::standard(&state, 0, VolkareFleeConsequence::None).unwrap();
        options.can_flee = can_flee;
        initiate_volkare_attack(&mut state, options).unwrap();
        let legal = enumerate_legal_actions(&state, 0);
        assert_eq!(legal.actions.len(), 1 + usize::from(can_flee));
        assert!(legal
            .actions
            .contains(&LegalAction::ResolveVolkareAttack { decision: FaceVolkareLimited }));
        assert_eq!(
            legal.actions.contains(&LegalAction::ResolveVolkareAttack { decision: Flee }),
            can_flee
        );
        let full_turn = LegalAction::ResolveVolkareAttack { decision: FaceVolkareFullTurn };
        assert!(apply_legal_action(&mut state, &mut undo, 0, &full_turn, legal.epoch).is_err());
        assert_eq!(enumerate_legal_actions(&state, 0).actions, legal.actions);
        assert!(state.combat.is_none());
    }
}

#[test]
fn volkare_attack_full_turn_flips_token_runs_end_turn_and_skips_next_turn() {
    let (mut state, mut undo) = attack_game();
    state.players[0].hand.extend([CARD_TRANQUILITY, CARD_WOUND].map(CardId::from));
    state.players[0].fame = 1;
    respond(&mut state, &mut undo, FaceVolkareFullTurn);
    assert!(state.players[0].flags.contains(PlayerFlags::ROUND_ORDER_TOKEN_FLIPPED));
    assert_eq!(source_dice_allowance(&state, 0), 1);
    assert!(enumerate_legal_actions(&state, 0)
        .actions
        .contains(&LegalAction::UseSkill { skill_id: SkillId::from(SKILL_ARYTHEA_BURNING_POWER) }));
    ranged_victory(&mut state, &mut undo);
    assert!(state.combat.is_none());
    assert_eq!(active_player_id(&state), Some(&state.players[0].id));
    assert!(state.players[0]
        .flags
        .contains(PlayerFlags::HAS_TAKEN_ACTION_THIS_TURN | PlayerFlags::HAS_COMBATTED_THIS_TURN));
    apply_enumerated(
        &mut state,
        &mut undo,
        |a| matches!(a, LegalAction::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_TRANQUILITY),
    );
    apply_enumerated(&mut state, &mut undo, |a| {
        matches!(a, LegalAction::ResolveChoice { choice_index: 0 })
    });
    assert!(state.players[0].hand.is_empty());
    apply_enumerated(&mut state, &mut undo, |a| *a == LegalAction::EndTurn);
    assert!(matches!(state.players[0].pending.active, Some(ActivePending::LevelUpReward(_))));
    assert!(state.last_volkare_attack_outcome.is_none());
    apply_enumerated(&mut state, &mut undo, |a| {
        matches!(a, LegalAction::ChooseLevelUpSkill { from_common_pool: false, .. })
    });
    apply_enumerated(&mut state, &mut undo, |a| {
        matches!(a, LegalAction::ChooseLevelUpAdvancedAction { .. })
    });
    assert_eq!(state.players[0].hand.len(), 5);
    assert_eq!(state.current_player_index, 2);
    let outcome = state.last_volkare_attack_outcome.as_ref().unwrap();
    assert!(outcome.took_full_turn && !outcome.fled);
    assert!(outcome.combat_outcome.as_ref().unwrap().volkare_army_defeated);
    assert!(state.pending_volkare_attack.is_none());
    // Make a second draw observable if skipping erroneously runs EndTurn.
    state.players[0].hand.pop();
    let hand = state.players[0].hand.clone();
    apply_enumerated_for(&mut state, &mut undo, 1, |a| {
        matches!(a, LegalAction::PlayCardBasic { .. })
    });
    apply_enumerated_for(&mut state, &mut undo, 1, |a| *a == LegalAction::EndTurn);
    assert_eq!(active_player_id(&state), Some(&state.players[1].id));
    assert!(!state.players[0].flags.contains(PlayerFlags::ROUND_ORDER_TOKEN_FLIPPED));
    assert_eq!(state.players[0].hand, hand);
}

#[test]
fn volkare_attack_full_turn_closes_an_announced_round_after_the_last_defender() {
    let (mut state, mut undo) = attack_game();
    state.end_of_round_announced_by = Some(state.players[1].id.clone());
    state.players_with_final_turn = vec![state.players[0].id.clone()];
    let old_round = state.round;
    respond(&mut state, &mut undo, FaceVolkareFullTurn);
    ranged_victory(&mut state, &mut undo);
    let result = apply_enumerated(&mut state, &mut undo, |a| *a == LegalAction::EndTurn);
    assert_eq!(state.round, old_round + 1);
    assert_eq!(state.round_phase, RoundPhase::TacticsSelection);
    assert!(state.pending_volkare_attack.is_none());
    let outcome = state.last_volkare_attack_outcome.as_ref().expect("round-ending defense");
    assert_eq!(outcome.target_player_idx, 0);
    assert!(outcome.took_full_turn && !outcome.fled);
    assert!(outcome.combat_outcome.as_ref().unwrap().volkare_army_defeated);
    assert!(state.players_with_final_turn.is_empty());
    assert!(result.events.iter().any(|event| {
        matches!(event, GameEvent::RoundEnded { round } if *round == old_round)
    }));
}

#[test]
fn volkare_attack_full_turn_empty_defender_spends_one_final_turn_on_skip() {
    let (mut state, mut undo) = attack_game();
    // Put the defender directly after Volkare to skip their slot at once.
    state.turn_order.swap(0, 2);
    state.scenario_end_triggered = true;
    state.final_turns_remaining = Some(2);
    state.players[0].deck.clear();
    state.players[0].pending.active = build_turn_start_tactic_pending(&state, 0, TACTIC_MANA_STEAL);
    respond(&mut state, &mut undo, FaceVolkareFullTurn);
    ranged_victory(&mut state, &mut undo);
    assert!(state.players[0].hand.is_empty());
    let legal = enumerate_legal_actions(&state, 0);
    assert!(!legal.actions.contains(&LegalAction::AnnounceEndOfRound));
    assert!(!legal.actions.contains(&LegalAction::ForfeitTurn));
    apply_enumerated(&mut state, &mut undo, |a| *a == LegalAction::EndTurn);
    assert_eq!(state.final_turns_remaining, Some(1));
    assert!(!state.game_ended);
    assert!(matches!(
        state.players[0].pending.active,
        Some(ActivePending::TacticDecision(PendingTacticDecision::ManaSteal))
    ));
    assert_eq!(active_player_id(&state), Some(&state.players[1].id));
}

fn assert_limited_handoff(state: &GameState, result: ApplyResult, victory: bool) {
    assert!(state.combat.is_none() && state.pending_volkare_attack.is_none());
    assert_eq!(state.current_player_index, 2);
    assert_eq!(interactive_player_id(state), Some(&state.players[1].id));
    assert!(!state.players[0].flags.contains(PlayerFlags::IS_OUT_OF_TURN_LIMITED_COMBAT));
    let outcome = state.last_volkare_attack_outcome.as_ref().unwrap();
    assert!(!outcome.fled && !outcome.took_full_turn);
    let combat = outcome.combat_outcome.as_ref().unwrap();
    assert_eq!(combat.volkare_army_defeated, victory);
    assert_eq!(combat.all_troops_in_combat_defeated, victory);
    assert_eq!(combat.troops_defeated.len(), usize::from(victory));
    let ended = result.events.iter().position(|e| matches!(e, GameEvent::CombatEnded { player_id, .. } if player_id == &state.players[0].id)).unwrap();
    let started = result.events.iter().position(|e| matches!(e, GameEvent::TurnStarted { player_id, .. } if player_id == &state.players[1].id)).unwrap();
    assert!(ended < started);
    assert!(!result.events.iter().any(|e| matches!(e, GameEvent::TurnEnded { .. })));
}

#[test]
fn volkare_attack_limited_cannot_borrow_a_once_per_turn_skill() {
    let (mut state, mut undo) = attack_game();
    let skill = SkillId::from(SKILL_ARYTHEA_BURNING_POWER);
    respond(&mut state, &mut undo, FaceVolkareFullTurn);
    assert!(crate::skills::activation::can_borrow_skill(&state, 0, &skill, None));

    let (mut state, mut undo) = attack_game();
    respond(&mut state, &mut undo, FaceVolkareLimited);
    assert!(!crate::skills::activation::can_borrow_skill(&state, 0, &skill, None));
}

#[test]
fn volkare_attack_limited_restricts_normal_die_and_once_per_turn_skills_without_end_turn() {
    let (mut state, mut undo) = attack_game();
    place_site(&mut state, SiteType::Mine);
    let player = &mut state.players[0];
    player.selected_tactic = Some(TacticId::from(TACTIC_THE_RIGHT_MOMENT));
    player.skills.push(SkillId::from(SKILL_BRAEVALAR_THUNDERSTORM));
    player.hand.push(CardId::from(CARD_MANA_DRAW));
    player.meditation_hand_limit_bonus = 2;
    player.fame = 1;
    let deck = player.deck.clone();
    respond(&mut state, &mut undo, FaceVolkareLimited);
    let legal = enumerate_legal_actions(&state, 0);
    assert_eq!(source_dice_allowance(&state, 0), 0);
    assert!(!legal
        .actions
        .iter()
        .any(|a| matches!(a, LegalAction::PlayCardPowered { .. } | LegalAction::ActivateTactic)));
    let burning_power =
        LegalAction::UseSkill { skill_id: SkillId::from(SKILL_ARYTHEA_BURNING_POWER) };
    assert!(!legal.actions.contains(&burning_power));
    assert!(apply_legal_action(&mut state, &mut undo, 0, &burning_power, legal.epoch).is_err());
    assert!(state.players[0].skill_cooldowns.used_this_turn.is_empty());
    apply_enumerated(
        &mut state,
        &mut undo,
        |a| matches!(a, LegalAction::UseSkill { skill_id } if skill_id.as_str() == SKILL_BRAEVALAR_THUNDERSTORM),
    );
    for _ in 0..2 {
        apply_enumerated(&mut state, &mut undo, |a| {
            matches!(a, LegalAction::ResolveChoice { choice_index: 0 })
        });
    }
    assert_eq!(state.players[0].pure_mana.len(), 2);
    apply_enumerated(
        &mut state,
        &mut undo,
        |a| matches!(a, LegalAction::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_MANA_DRAW),
    );
    assert_eq!(source_dice_allowance(&state, 0), 1);
    let mut expected_rng = state.rng;
    let rerolled = ManaColor::roll(&mut expected_rng);
    let result = ranged_victory(&mut state, &mut undo);
    assert_limited_handoff(&state, result, true);
    let player = &state.players[0];
    assert_eq!((player.fame, player.level), (3, 1));
    assert!(player.pending.active.is_none());
    assert_eq!(player.crystals.blue, 0);
    assert_eq!(player.meditation_hand_limit_bonus, 2);
    assert_eq!(player.deck, deck);
    assert!(player.hand.is_empty() && player.play_area.is_empty());
    assert_eq!(player.discard, [CARD_MANA_DRAW, CARD_SWIFTNESS].map(CardId::from));
    assert!(player.used_die_ids.is_empty() && player.pure_mana.is_empty());
    assert_eq!(state.source.dice[0].taken_by_player_id, None);
    assert_eq!(state.source.dice[0].color, rerolled);
    assert_eq!(state.rng, expected_rng);
    assert_eq!(source_dice_allowance(&state, 0), 1);
}

#[test]
fn volkare_attack_limited_attack_exit_preserves_flipped_token_and_glade_wounds() {
    let (mut state, mut undo) = attack_game();
    place_site(&mut state, SiteType::MagicalGlade);
    state.players[0].flags.insert(PlayerFlags::ROUND_ORDER_TOKEN_FLIPPED);
    state.players[0].pending.active = build_turn_start_tactic_pending(&state, 0, TACTIC_MANA_STEAL);
    state.players[0].hand.push(CardId::from(CARD_MANA_DRAW));
    respond(&mut state, &mut undo, FaceVolkareLimited);
    apply_enumerated(
        &mut state,
        &mut undo,
        |a| matches!(a, LegalAction::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_MANA_DRAW),
    );
    // Without any units, Block automatically assigns all damage to the hero.
    for phase in [CombatPhase::Block, CombatPhase::AssignDamage, CombatPhase::Attack] {
        apply_enumerated(&mut state, &mut undo, |a| *a == LegalAction::EndCombatPhase);
        assert_eq!(state.combat.as_ref().unwrap().phase, phase);
    }
    let hand = state.players[0].hand.clone();
    assert!(hand.contains(&CardId::from(CARD_WOUND)));
    let result = apply_enumerated(&mut state, &mut undo, |a| *a == LegalAction::EndCombatPhase);
    assert_limited_handoff(&state, result, false);
    let player = &state.players[0];
    assert!(player.flags.contains(PlayerFlags::ROUND_ORDER_TOKEN_FLIPPED));
    assert_eq!(player.hand, hand);
    assert!(player.play_area.is_empty() && player.discard.contains(&CardId::from(CARD_MANA_DRAW)));
    assert!(matches!(
        player.pending.active,
        Some(ActivePending::TacticDecision(PendingTacticDecision::ManaSteal))
    ));
}

#[test]
fn volkare_attack_limited_accepts_reserved_mana_crystals_and_tokens_but_blocks_time_bending() {
    let (mut state, mut undo) = attack_game();
    respond(&mut state, &mut undo, FaceVolkareLimited);
    for source in [ManaSourceType::Die, ManaSourceType::Crystal, ManaSourceType::Token] {
        let mut game = state.clone();
        let player = &mut game.players[0];
        match source {
            ManaSourceType::Die => {
                let die = &mut game.source.dice[0];
                die.taken_by_player_id = Some(player.id.clone());
                player.tactic_state.stored_mana_die =
                    Some(StoredManaDie { die_id: die.id.clone(), color: die.color });
            }
            ManaSourceType::Crystal => player.crystals.white = 1,
            ManaSourceType::Token => player.pure_mana.push(ManaToken {
                color: ManaColor::White,
                source: ManaTokenSource::Effect,
                cannot_power_spells: false,
            }),
        }
        apply_enumerated(
            &mut game,
            &mut UndoStack::new(),
            |a| matches!(a, LegalAction::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_SWIFTNESS),
        );
        assert_eq!(game.players[0].combat_accumulator.attack.ranged, 3);
    }
    state.time_of_day = TimeOfDay::Night;
    state.players[0].hand = vec![CardId::from(CARD_SPACE_BENDING)];
    for color in [ManaColor::Blue, ManaColor::Black] {
        state.players[0].pure_mana.push(ManaToken {
            color,
            source: ManaTokenSource::Effect,
            cannot_power_spells: false,
        });
    }
    assert!(matches!(
        crate::card_play::play_card(&mut state, 0, 0, true, None),
        Err(crate::card_play::CardPlayError::NotPowerable)
    ));
}

#[test]
fn volkare_attack_limited_discards_powered_box_without_losing_the_revealed_artifact() {
    use mk_data::cards::{CARD_MYSTERIOUS_BOX, CARD_RUBY_RING};
    let (mut state, mut undo) = attack_game();
    state.players[0].hand = vec![CardId::from(CARD_MYSTERIOUS_BOX)];
    let tail = state.decks.artifact_deck.clone();
    state.offers.artifacts.clear();
    state.decks.artifact_deck = std::iter::once(CardId::from(CARD_RUBY_RING))
        .chain(tail.iter().cloned())
        .collect();
    state.decks.artifact_deck_initialized = true;
    let mut expected = tail.clone();
    expected.push(CardId::from(CARD_RUBY_RING));
    respond(&mut state, &mut undo, FaceVolkareLimited);
    apply_enumerated(&mut state, &mut undo, |a| {
        matches!(a, LegalAction::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_MYSTERIOUS_BOX)
    });
    apply_enumerated(&mut state, &mut undo, |a| {
        matches!(a, LegalAction::ResolveChoice { choice_index: 1 })
    });
    assert_eq!(state.decks.artifact_deck, tail);
    for _ in 0..4 {
        apply_enumerated(&mut state, &mut undo, |a| *a == LegalAction::EndCombatPhase);
    }
    assert!(state.combat.is_none());
    assert_eq!(state.players[0].discard, [CardId::from(CARD_MYSTERIOUS_BOX)]);
    assert_eq!(state.decks.artifact_deck, expected);
}

#[test]
fn volkare_attack_limited_search_scores_wounds_and_knockout_after_cleanup() {
    use crate::combat_search::{search_combat, CombatSearchConfig};

    let (mut state, mut undo) = attack_game();
    state.players[0].hand.clear();
    state.players[0].skills.clear();
    state.volkare.as_mut().unwrap().army.as_mut().unwrap().tokens.push(prowlers(2));
    respond(&mut state, &mut undo, FaceVolkareLimited);
    for _ in 0..3 {
        apply_enumerated(&mut state, &mut undo, |a| *a == LegalAction::EndCombatPhase);
    }
    let player = &state.players[0];
    let damage = player.wounds_received_this_turn.hand;
    assert!(damage >= 5 && player.flags.contains(PlayerFlags::KNOCKED_OUT));
    let config = CombatSearchConfig { seed_rollouts: 0, ..Default::default() };
    let result = search_combat(&state, &config);
    assert_eq!(result.actions.last(), Some(&LegalAction::EndCombatPhase));
    assert_eq!(result.wounds_taken, damage);
    assert!(result.knocked_out);
    assert_eq!(
        result.score,
        -f64::from(damage) * config.eval_weights.wound - config.eval_weights.knocked_out_penalty
    );
    apply_enumerated(&mut state, &mut undo, |a| *a == LegalAction::EndCombatPhase);
    assert!(!state.players[0].flags.contains(PlayerFlags::KNOCKED_OUT));
    assert_eq!(state.players[0].wounds_received_this_turn.hand, 0);
}

#[test]
fn volkare_attack_grants_starting_mana_only_for_full_turn() {
    use mk_data::cards::CARD_MANA_CLAIM;
    use mk_types::modifier::{ModifierDuration, ModifierEffect, ModifierScope, ModifierSource};

    let (mut state, _) = attack_game();
    place_site(&mut state, SiteType::MagicalGlade);
    let player_id = state.players[0].id.clone();
    let claimed_die_id = state.source.dice[0].id.clone();
    crate::modifiers::push_modifier(
        &mut state,
        0,
        CARD_MANA_CLAIM,
        ModifierSource::Card { card_id: CardId::from(CARD_MANA_CLAIM), player_id },
        ModifierDuration::Round,
        ModifierScope::SelfScope,
        ModifierEffect::ManaClaimSustained { color: BasicManaColor::White, claimed_die_id },
    );
    for decision in [FaceVolkareFullTurn, FaceVolkareLimited, Flee] {
        let mut game = state.clone();
        let options = VolkareAttackOptions::standard(&game, 0, VolkareFleeConsequence::None).unwrap();
        initiate_volkare_attack(&mut game, options).unwrap();
        apply_enumerated(&mut game, &mut UndoStack::new(), |a| {
            *a == LegalAction::ResolveVolkareAttack { decision }
        });
        let colors: Vec<_> = game.players[0].pure_mana.iter().map(|m| m.color).collect();
        if decision == FaceVolkareFullTurn {
            assert_eq!(colors, [ManaColor::White, ManaColor::Gold]);
        } else {
            assert!(colors.is_empty());
        }
    }
}

#[test]
fn volkare_attack_solo_full_turn_opens_the_next_interactive_skill_window() {
    use mk_data::skills::SKILL_NOROWAS_PRAYER_OF_WEATHER;
    let (mut state, mut undo) = attack_game();
    state.players.truncate(1);
    state.turn_order.truncate(2);
    let skill_id = SkillId::from(SKILL_NOROWAS_PRAYER_OF_WEATHER);
    state.interactive_skill_center.push(InteractiveSkillPlacement {
        skill_id: skill_id.clone(),
        owner_id: state.players[0].id.clone(),
        placement_turn: state.turn_number,
        payload: InteractiveSkillPayload::PrayerOfWeather,
    });
    let action = LegalAction::ReturnInteractiveSkill { skill_id };
    let mut limited = state.clone();
    respond(&mut limited, &mut UndoStack::new(), FaceVolkareLimited);
    assert!(!enumerate_legal_actions(&limited, 0).actions.contains(&action));
    respond(&mut state, &mut undo, FaceVolkareFullTurn);
    assert!(enumerate_legal_actions(&state, 0).actions.contains(&action));
}

#[test]
fn volkare_attack_skipped_slot_does_not_expire_new_full_turn_placements() {
    use mk_data::skills::SKILL_NOROWAS_PRAYER_OF_WEATHER;
    let (mut state, mut undo) = attack_game();
    state.turn_order.swap(0, 2);
    let skill_id = SkillId::from(SKILL_NOROWAS_PRAYER_OF_WEATHER);
    state.players[0].skills.push(skill_id.clone());
    respond(&mut state, &mut undo, FaceVolkareFullTurn);
    ranged_victory(&mut state, &mut undo);
    apply_enumerated(&mut state, &mut undo, |a| {
        matches!(a, LegalAction::UseSkill { skill_id: id } if *id == skill_id)
    });
    assert_eq!(state.interactive_skill_center.len(), 1);
    apply_enumerated(&mut state, &mut undo, |a| *a == LegalAction::EndTurn);
    assert!(!state.players[0].flags.contains(PlayerFlags::ROUND_ORDER_TOKEN_FLIPPED));
    assert!(enumerate_legal_actions(&state, 1).actions.contains(
        &LegalAction::ReturnInteractiveSkill { skill_id }
    ));
}

#[test]
fn volkare_attack_allows_defender_natures_vengeance_return_and_blocks_bystander() {
    use mk_data::skills::SKILL_BRAEVALAR_NATURES_VENGEANCE;
    use mk_types::modifier::{EnemyStat, ModifierEffect, ModifierSource};

    const BYSTANDER_ID: &str = "player_2";

    let (mut state, mut undo) = attack_game();
    let mut bystander = state.players[1].clone();
    bystander.id = PlayerId::from(BYSTANDER_ID);
    bystander.hero = Hero::Tovak;
    bystander.skills.clear();
    state.players.push(bystander);
    state.turn_order.push(PlayerId::from(BYSTANDER_ID));

    let skill_id = SkillId::from(SKILL_BRAEVALAR_NATURES_VENGEANCE);
    state.players[1].skills.push(skill_id.clone());
    crate::skills::skills_interactive::place_skill_in_center(
        &mut state,
        1,
        &skill_id,
        InteractiveSkillPayload::NaturesVengeance,
    );
    let return_action = LegalAction::ReturnInteractiveSkill {
        skill_id: skill_id.clone(),
    };

    respond(&mut state, &mut undo, FaceVolkareFullTurn);
    let mut combat_undo = UndoStack::new();
    combat_undo.save(&state);
    assert!(!combat_undo.is_checkpoint_active());

    // Bystander player 2 cannot return Nature's Vengeance during player 0's Volkare defense.
    let p2_legal = enumerate_legal_actions(&state, 2);
    assert!(!p2_legal.actions.contains(&return_action));
    assert!(
        apply_legal_action(&mut state, &mut combat_undo, 2, &return_action, p2_legal.epoch)
            .is_err()
    );
    assert_eq!(state.interactive_skill_center.len(), 1);
    assert!(!combat_undo.is_checkpoint_active());

    // Defending player 0 CAN return Nature's Vengeance against Volkare's eligible enemy.
    let p0_legal = enumerate_legal_actions(&state, 0);
    assert!(p0_legal.actions.contains(&return_action));
    apply_legal_action(&mut state, &mut combat_undo, 0, &return_action, p0_legal.epoch).unwrap();
    assert!(state.interactive_skill_center.is_empty());
    let p0_id = &state.players[0].id;
    assert!(state.active_modifiers.iter().any(|m| {
        matches!(
            &m.source,
            ModifierSource::Skill { skill_id: sid, player_id }
                if *sid == skill_id && player_id == p0_id
        ) && matches!(
            m.effect,
            ModifierEffect::EnemyStat {
                stat: EnemyStat::Attack,
                amount: -1,
                ..
            }
        )
    }));
}

#[test]
fn volkare_attack_stashes_and_preserves_deferred_tactic_pending_across_choices() {
    use mk_types::pending::{ActivePending, PendingTacticDecision};

    // 1. Flee restores the stashed turn-start tactic pending on exit.
    let (mut flee_state, mut flee_undo) = attack_game();
    flee_state.players[0].pending.active =
        build_turn_start_tactic_pending(&flee_state, 0, TACTIC_MANA_STEAL);
    assert!(matches!(
        flee_state.players[0].pending.active,
        Some(ActivePending::TacticDecision(PendingTacticDecision::ManaSteal))
    ));
    let flee_options = VolkareAttackOptions::standard(
        &flee_state,
        0,
        VolkareFleeConsequence::None,
    )
    .unwrap();
    initiate_volkare_attack(&mut flee_state, flee_options).unwrap();
    assert!(flee_state.players[0].pending.stashed_turn_start_pending.is_some());
    apply_enumerated(&mut flee_state, &mut flee_undo, |a| {
        matches!(a, LegalAction::ResolveVolkareAttack { decision: Flee })
    });
    assert!(flee_state.players[0].pending.stashed_turn_start_pending.is_none());
    assert!(
        matches!(
            flee_state.players[0].pending.active,
            Some(ActivePending::TacticDecision(PendingTacticDecision::ManaSteal))
        ),
        "Volkare Flee must restore stashed ManaSteal pending"
    );

    // 2. Limited combat: resolving an in-combat PendingChoice must NOT prematurely restore
    //    ManaSteal mid-encounter; it restores only when the Volkare encounter exits.
    use mk_data::skills::SKILL_ARYTHEA_DARK_FIRE_MAGIC;
    let (mut state, mut undo) = attack_game();
    let dark_fire = SkillId::from(SKILL_ARYTHEA_DARK_FIRE_MAGIC);
    state.players[0].skills.push(dark_fire.clone());
    state.players[0].pending.active = build_turn_start_tactic_pending(&state, 0, TACTIC_MANA_STEAL);

    respond(&mut state, &mut undo, FaceVolkareLimited);
    assert!(state.players[0].pending.active.is_none());
    assert!(state.players[0].pending.stashed_turn_start_pending.is_some());

    // Use Dark Fire Magic -> opens a PendingChoice inside Volkare combat without touching dice.
    apply_enumerated(&mut state, &mut undo, |a| {
        matches!(a, LegalAction::UseSkill { skill_id } if *skill_id == dark_fire)
    });
    assert!(matches!(
        state.players[0].pending.active,
        Some(ActivePending::Choice(_))
    ));
    apply_enumerated(&mut state, &mut undo, |a| {
        matches!(a, LegalAction::ResolveChoice { choice_index: 0 })
    });
    assert!(
        state.players[0].pending.active.is_none(),
        "In-combat ResolveChoice must NOT prematurely restore Volkare-stashed ManaSteal"
    );
    assert!(state.players[0].pending.stashed_turn_start_pending.is_some());

    // Grant 1 white crystal so powered Swiftness can be paid under FaceVolkareLimited's
    // 0 Source-die allowance without altering the Source dice for ManaSteal.
    state.players[0].crystals.white = 1;
    ranged_victory(&mut state, &mut undo);
    assert!(state.players[0].pending.stashed_turn_start_pending.is_none());
    assert!(
        matches!(
            state.players[0].pending.active,
            Some(ActivePending::TacticDecision(PendingTacticDecision::ManaSteal))
        ),
        "Exiting Volkare combat must restore stashed ManaSteal pending"
    );
}
