//! Lost Legion "Slowing Down the Leader — Ghostly Attacks" catch-up variant (#505).
//!
//! Keeps one face-down Brown and one face-down Red enemy token next to the Fame track
//! (hidden from clients in `ClientGameState` until End of Turn reveal). Whenever a player
//! levels up, the highest earned trigger is recorded in `pending_turn_triggers`; at End of
//! Turn the triggered token(s) are revealed into `queued_attacks[player_idx]` and
//! immediately replenished from `state.enemy_tokens`. Before that player's next turn (or
//! before skipping a flipped regular turn), the player chooses `FullTurn` (unavailable if
//! `ROUND_ORDER_TOKEN_FLIPPED` is set) or `LimitedCombat` (reusing
//! `PlayerFlags::IS_OUT_OF_TURN_LIMITED_COMBAT`).

use mk_data::enemies::get_enemy;
use mk_data::enemy_piles::enemy_id_from_token;
use mk_data::pile_helpers::TokenPileStore;
use mk_data::scenarios::is_cooperative_scenario;
use mk_types::enums::{CombatContext, EnemyColor};
use mk_types::ids::EnemyTokenId;
use mk_types::legal_action::GhostlyAttackDecision;
use mk_types::pending::{ActivePending, PendingGhostlyAttackChoice};
use mk_types::rng::RngState;
use mk_types::state::{
    EnemyTokenPiles, GameState, GhostlyAttackPhase, GhostlyAttackTrigger, GhostlyAttacksState,
    PendingGhostlyAttack, PlayerFlags, ScenarioConfig,
};

use crate::action_pipeline::{ApplyError, ApplyResult};
use crate::combat::{execute_enter_combat_entries, CombatEnemyEntry, EnterCombatOptions};

/// Initialize the face-down Brown and Red Ghostly Attack tokens during multiplayer setup.
///
/// Returns `None` (without touching `rng` or `enemy_tokens`) when the variant is disabled,
/// for solo games (`player_count < 2`), or for cooperative scenarios.
pub(crate) fn init_ghostly_attacks_if_enabled(
    scenario_config: &ScenarioConfig,
    player_count: usize,
    enemy_tokens: &mut EnemyTokenPiles,
    rng: &mut RngState,
) -> Option<GhostlyAttacksState> {
    if !scenario_config.ghostly_attacks_enabled
        || player_count < 2
        || is_cooperative_scenario(scenario_config)
    {
        return None;
    }

    let brown_token = enemy_tokens.draw_token(EnemyColor::Brown, rng);
    let red_token = enemy_tokens.draw_token(EnemyColor::Red, rng);
    Some(GhostlyAttacksState {
        brown_token,
        red_token,
        pending_turn_triggers: Default::default(),
        queued_attacks: Default::default(),
    })
}

/// Evaluate which Ghostly Attack token(s) trigger when `player_idx` reaches `new_level`.
///
/// Compares `my_level = new_level.max(1)` against all other non-eliminated players'
/// levels (floored at `1`):
/// - `d_all = my_level - max_other`, `d_last = my_level - min_other`
/// - `d_all >= 4 || d_last >= 5` -> `Both`
/// - `d_all >= 3 || d_last >= 4` -> `Red`
/// - `d_all >= 2 || d_last >= 3` -> `Brown`
/// - otherwise `None`
pub fn evaluate_trigger_for_level(
    state: &GameState,
    player_idx: usize,
    new_level: u32,
) -> Option<GhostlyAttackTrigger> {
    let player = state.players.get(player_idx)?;
    if player.flags.contains(PlayerFlags::ELIMINATED) {
        return None;
    }

    let mut min_other: Option<u32> = None;
    let mut max_other: Option<u32> = None;
    for (idx, other) in state.players.iter().enumerate() {
        if idx == player_idx || other.flags.contains(PlayerFlags::ELIMINATED) {
            continue;
        }
        let lvl = other.level.max(1);
        min_other = Some(min_other.map_or(lvl, |m| m.min(lvl)));
        max_other = Some(max_other.map_or(lvl, |m| m.max(lvl)));
    }

    let (min_other, max_other) = (min_other?, max_other?);
    let my_level = new_level.max(1);
    let d_all = my_level.saturating_sub(max_other);
    let d_last = my_level.saturating_sub(min_other);

    if d_all >= 4 || d_last >= 5 {
        Some(GhostlyAttackTrigger::Both)
    } else if d_all >= 3 || d_last >= 4 {
        Some(GhostlyAttackTrigger::Red)
    } else if d_all >= 2 || d_last >= 3 {
        Some(GhostlyAttackTrigger::Brown)
    } else {
        None
    }
}

/// Record the highest Ghostly Attack trigger earned by `player_idx` upon reaching `new_level`.
///
/// Deferring reveal/replenish to End of Turn keeps reversible mid-turn level-ups
/// (e.g., `UseBannerFear`) from leaking hidden enemy pile contents before finalizing.
pub(crate) fn record_turn_trigger_for_level_up(
    state: &mut GameState,
    player_idx: usize,
    new_level: u32,
) {
    if state.ghostly_attacks.is_none() {
        return;
    }
    let Some(trigger) = evaluate_trigger_for_level(state, player_idx, new_level) else {
        return;
    };
    if let Some(ref mut ghostly) = state.ghostly_attacks {
        ghostly
            .pending_turn_triggers
            .entry(player_idx)
            .and_modify(|current| *current = (*current).max(trigger))
            .or_insert(trigger);
    }
}

/// Reveal any pending turn trigger for `player_idx` into `queued_attacks` and immediately
/// replenish the face-down Fame track slot(s) from `state.enemy_tokens`.
pub(crate) fn reveal_and_replenish_for_player(state: &mut GameState, player_idx: usize) {
    let trigger = state
        .ghostly_attacks
        .as_mut()
        .and_then(|g| g.pending_turn_triggers.remove(&player_idx));
    let Some(trigger) = trigger else {
        return;
    };

    let reveal_brown = matches!(
        trigger,
        GhostlyAttackTrigger::Brown | GhostlyAttackTrigger::Both
    );
    let reveal_red = matches!(
        trigger,
        GhostlyAttackTrigger::Red | GhostlyAttackTrigger::Both
    );

    let mut revealed: Vec<EnemyTokenId> = Vec::with_capacity(2);
    if reveal_brown {
        let taken = state
            .ghostly_attacks
            .as_mut()
            .and_then(|g| g.brown_token.take());
        if let Some(token) = taken {
            revealed.push(token);
        }
        let replacement = state
            .enemy_tokens
            .draw_token(EnemyColor::Brown, &mut state.rng);
        if let Some(ref mut ghostly) = state.ghostly_attacks {
            ghostly.brown_token = replacement;
        }
    }
    if reveal_red {
        let taken = state
            .ghostly_attacks
            .as_mut()
            .and_then(|g| g.red_token.take());
        if let Some(token) = taken {
            revealed.push(token);
        }
        let replacement = state
            .enemy_tokens
            .draw_token(EnemyColor::Red, &mut state.rng);
        if let Some(ref mut ghostly) = state.ghostly_attacks {
            ghostly.red_token = replacement;
        }
    }

    if !revealed.is_empty() {
        if let Some(ref mut ghostly) = state.ghostly_attacks {
            ghostly
                .queued_attacks
                .entry(player_idx)
                .or_default()
                .extend(revealed);
        }
    }
}

/// Discard Ghostly Attack tokens back to their matching color discard piles.
pub(crate) fn discard_ghostly_tokens(
    enemy_tokens: &mut EnemyTokenPiles,
    token_ids: &[EnemyTokenId],
) {
    for token_id in token_ids {
        if let Some(def) = get_enemy(&enemy_id_from_token(token_id)) {
            enemy_tokens.discard_token(def.color, token_id);
        }
    }
}

/// Intercept `player_idx`'s upcoming turn slot if they have revealed Ghostly Attack tokens
/// queued. Returns `true` when `ActivePending::GhostlyAttack` was installed.
pub(crate) fn maybe_trigger_for_turn_slot(
    state: &mut GameState,
    player_idx: usize,
    turn_slot_initialized: bool,
) -> bool {
    if state.pending_ghostly_attack.is_some() || state.combat.is_some() {
        return false;
    }
    let Some(token_ids) = state
        .ghostly_attacks
        .as_mut()
        .and_then(|g| g.queued_attacks.remove(&player_idx))
    else {
        return false;
    };
    if token_ids.is_empty() {
        return false;
    }
    let Some(player) = state.players.get_mut(player_idx) else {
        discard_ghostly_tokens(&mut state.enemy_tokens, &token_ids);
        return false;
    };
    if player.flags.contains(PlayerFlags::ELIMINATED) {
        discard_ghostly_tokens(&mut state.enemy_tokens, &token_ids);
        return false;
    }

    let token_already_flipped = player
        .flags
        .contains(PlayerFlags::ROUND_ORDER_TOKEN_FLIPPED);
    player.pending.stash_turn_start_pending();
    player.pending.active = Some(ActivePending::GhostlyAttack(PendingGhostlyAttackChoice {
        token_ids: token_ids.clone(),
        token_already_flipped,
    }));
    state.pending_ghostly_attack = Some(PendingGhostlyAttack {
        target_player_idx: player_idx,
        token_ids,
        phase: GhostlyAttackPhase::AwaitingResponse,
        turn_slot_initialized,
    });
    true
}

/// Resolve a player's `FullTurn` or `LimitedCombat` response to a queued Ghostly Attack.
pub(crate) fn apply_resolve_ghostly_attack(
    state: &mut GameState,
    player_idx: usize,
    decision: GhostlyAttackDecision,
) -> Result<ApplyResult, ApplyError> {
    let (token_ids, turn_slot_initialized) = {
        let attack = state
            .pending_ghostly_attack
            .as_ref()
            .filter(|a| {
                a.phase == GhostlyAttackPhase::AwaitingResponse
                    && a.target_player_idx == player_idx
            })
            .ok_or_else(|| {
                ApplyError::InternalError("No Ghostly Attack awaiting this player".into())
            })?;
        (attack.token_ids.clone(), attack.turn_slot_initialized)
    };
    if state.combat.is_some() {
        return Err(ApplyError::InternalError(
            "ResolveGhostlyAttack: already in combat".into(),
        ));
    }

    let full_turn = decision == GhostlyAttackDecision::FullTurn;
    if full_turn
        && state.players[player_idx]
            .flags
            .contains(PlayerFlags::ROUND_ORDER_TOKEN_FLIPPED)
    {
        return Err(ApplyError::InternalError(
            "ResolveGhostlyAttack: Round Order token already flipped".into(),
        ));
    }

    let entries: Vec<CombatEnemyEntry> = token_ids
        .into_iter()
        .map(|tok| CombatEnemyEntry::encounter_only(tok, false))
        .collect();
    // Validate and install combat before clearing the pending prompt or mutating turn state.
    execute_enter_combat_entries(
        state,
        player_idx,
        &entries,
        false,
        None,
        EnterCombatOptions {
            units_allowed: true,
            night_mana_rules: false,
            combat_context: CombatContext::GhostlyAttack,
            ..Default::default()
        },
    )
    .map_err(|err| ApplyError::InternalError(format!("Ghostly Attack combat: {err:?}")))?;

    state.players[player_idx].pending.active = None;
    let attack = state
        .pending_ghostly_attack
        .as_mut()
        .expect("validated pending ghostly attack");

    if full_turn {
        attack.phase = GhostlyAttackPhase::InFullTurn;
        if !turn_slot_initialized {
            // Delay turn-start tactic pending restoration, Plunder, and Sparing Power until
            // Ghostly Combat ends so they do not block the combat prompt.
            crate::end_turn::start_player_turn(state, player_idx);
        }
    } else {
        state.players[player_idx]
            .flags
            .insert(PlayerFlags::IS_OUT_OF_TURN_LIMITED_COMBAT);
        attack.phase = GhostlyAttackPhase::InLimitedCombat;
    }

    Ok(ApplyResult {
        needs_reenumeration: true,
        game_ended: false,
        events: Vec::new(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::action_pipeline::apply_legal_action;
    use crate::client_state::to_client_state;
    use crate::end_turn::{end_round, process_level_ups_pub};
    use crate::legal_actions::enumerate_legal_actions_with_undo;
    use crate::mana::source_dice_allowance;
    use crate::setup::{create_multiplayer_game, create_two_player_game};
    use crate::undo::UndoStack;
    use mk_data::cards::{
        CARD_BANNER_OF_GLORY, CARD_MANA_DRAW, CARD_MARCH, CARD_SPACE_BENDING, CARD_SWIFTNESS,
        CARD_WOUND,
    };
    use mk_data::enemies::{ENEMY_DIGGERS, ENEMY_ORC_SUMMONERS, ENEMY_PROWLERS, ENEMY_THUGS_GRAY};
    use mk_data::enemy_piles::format_enemy_token_id;
    use mk_data::scenarios::{
        first_reconnaissance_2p, first_reconnaissance_3p, full_cooperation_2p,
        SCENARIO_FIRST_RECONNAISSANCE_2P, SCENARIO_FIRST_RECONNAISSANCE_3P,
        SCENARIO_FULL_COOPERATION_2P,
    };
    use mk_data::skills::{SKILL_ARYTHEA_BURNING_POWER, SKILL_BRAEVALAR_THUNDERSTORM};
    use mk_data::tactics::TACTIC_THE_RIGHT_MOMENT;
    use mk_data::units::UNIT_UTEM_CROSSBOWMEN;
    use mk_types::enums::{BasicManaColor, CombatPhase, Hero, ManaColor, RoundPhase, UnitState};
    use mk_types::ids::{CardId, SkillId, TacticId, UnitId, UnitInstanceId};
    use mk_types::legal_action::LegalAction;
    use mk_types::modifier::{
        ActiveModifier, ModifierDuration, ModifierEffect, ModifierScope, ModifierSource,
    };
    use mk_types::state::{BannerAttachment, CombatEnemyOrigin, PlayerUnit};

    fn setup_ghostly_2p(seed: u32) -> (GameState, UndoStack) {
        let mut cfg = first_reconnaissance_2p();
        cfg.ghostly_attacks_enabled = true;
        let mut state = create_multiplayer_game(
            seed,
            &[Hero::Arythea, Hero::Tovak],
            cfg,
            SCENARIO_FIRST_RECONNAISSANCE_2P,
        );
        state.round_phase = RoundPhase::PlayerTurns;
        state.current_player_index = 0;
        (state, UndoStack::new())
    }

    fn setup_ghostly_3p(seed: u32) -> GameState {
        let mut cfg = first_reconnaissance_3p();
        cfg.ghostly_attacks_enabled = true;
        let mut state = create_multiplayer_game(
            seed,
            &[Hero::Arythea, Hero::Tovak, Hero::Norowas],
            cfg,
            SCENARIO_FIRST_RECONNAISSANCE_3P,
        );
        state.round_phase = RoundPhase::PlayerTurns;
        state.current_player_index = 0;
        state
    }

    fn apply_ok(state: &mut GameState, undo: &mut UndoStack, player_idx: usize, action: LegalAction) {
        let legal = enumerate_legal_actions_with_undo(state, player_idx, undo);
        assert!(
            legal.actions.contains(&action),
            "expected action {action:?} to be legal; got: {:?}",
            legal.actions
        );
        apply_legal_action(state, undo, player_idx, &action, legal.epoch).unwrap();
    }

    #[test]
    fn setup_disabled_and_coop_have_zero_rng_impact() {
        let cfg = first_reconnaissance_2p();
        let baseline = create_two_player_game(77, Hero::Arythea, Hero::Tovak);
        assert!(baseline.ghostly_attacks.is_none());
        let plain = create_multiplayer_game(
            77,
            &[Hero::Arythea, Hero::Tovak],
            cfg,
            SCENARIO_FIRST_RECONNAISSANCE_2P,
        );
        assert_eq!(plain.rng.seed, baseline.rng.seed);
        assert_eq!(plain.enemy_tokens.brown_draw, baseline.enemy_tokens.brown_draw);
        assert_eq!(plain.enemy_tokens.red_draw, baseline.enemy_tokens.red_draw);

        let mut coop_cfg = full_cooperation_2p();
        coop_cfg.ghostly_attacks_enabled = true;
        let coop = create_multiplayer_game(
            77,
            &[Hero::Arythea, Hero::Tovak],
            coop_cfg,
            SCENARIO_FULL_COOPERATION_2P,
        );
        assert!(coop.ghostly_attacks.is_none());
    }

    #[test]
    fn ghostly_level_distance_and_special_cases() {
        // 2-player checks
        let (mut state, _) = setup_ghostly_2p(11);
        state.players[0].level = 1;
        state.players[1].level = 1;
        // 1 -> 2 is always safe.
        assert_eq!(evaluate_trigger_for_level(&state, 0, 2), None);
        // 2 -> 3 in 2P: d_all = 2, d_last = 2 => Brown.
        assert_eq!(
            evaluate_trigger_for_level(&state, 0, 3),
            Some(GhostlyAttackTrigger::Brown)
        );
        // d_all = 3 => Red.
        assert_eq!(
            evaluate_trigger_for_level(&state, 0, 4),
            Some(GhostlyAttackTrigger::Red)
        );
        // d_all = 4+ => Both.
        assert_eq!(
            evaluate_trigger_for_level(&state, 0, 5),
            Some(GhostlyAttackTrigger::Both)
        );
        assert_eq!(
            evaluate_trigger_for_level(&state, 0, 6),
            Some(GhostlyAttackTrigger::Both)
        );

        // 3-player checks
        let mut s3 = setup_ghostly_3p(12);
        // [4, 3, 1] -> d_all = 1, d_last = 3 => Brown.
        s3.players[1].level = 3;
        s3.players[2].level = 1;
        assert_eq!(
            evaluate_trigger_for_level(&s3, 0, 4),
            Some(GhostlyAttackTrigger::Brown)
        );
        // Eliminated player excluded: with P2 eliminated, remaining other is level 3 -> None.
        s3.players[2].flags.insert(PlayerFlags::ELIMINATED);
        assert_eq!(evaluate_trigger_for_level(&s3, 0, 4), None);
        s3.players[2].flags.remove(PlayerFlags::ELIMINATED);

        // [4, 2, 2] -> d_all = 2, d_last = 2 => Brown.
        s3.players[1].level = 2;
        s3.players[2].level = 2;
        assert_eq!(
            evaluate_trigger_for_level(&s3, 0, 4),
            Some(GhostlyAttackTrigger::Brown)
        );
        // [3, 2, 1] -> d_all = 1, d_last = 2 => None.
        s3.players[1].level = 2;
        s3.players[2].level = 1;
        assert_eq!(evaluate_trigger_for_level(&s3, 0, 3), None);
        // [5, 2, 2] -> d_all = 3, d_last = 3 => Red.
        s3.players[1].level = 2;
        s3.players[2].level = 2;
        assert_eq!(
            evaluate_trigger_for_level(&s3, 0, 5),
            Some(GhostlyAttackTrigger::Red)
        );
    }

    #[test]
    fn ghostly_reveal_replenish_and_no_attack_phase_no_rewards() {
        let (mut state, mut undo) = setup_ghostly_2p(21);
        state.scenario_config.just_fame_variant = true;
        let initial_brown = state.ghostly_attacks.as_ref().unwrap().brown_token.clone().unwrap();
        let initial_red = state.ghostly_attacks.as_ref().unwrap().red_token.clone().unwrap();

        // Client projection hides face-down token IDs while showing slots are occupied.
        let view = to_client_state(&state, &state.players[0].id);
        let client_ghostly = view.ghostly_attacks.as_ref().unwrap();
        assert!(client_ghostly.has_brown_token);
        assert!(client_ghostly.has_red_token);
        assert!(client_ghostly.queued_attacks.is_empty());

        // Trigger Brown at end of P0's turn -> P0 reaches level 3 (vs P1 level 1).
        state.players[0].fame = 8; // Level 3 threshold is 8
        process_level_ups_pub(&mut state, 0);
        assert_eq!(state.players[0].level, 3);
        assert_eq!(
            state.ghostly_attacks.as_ref().unwrap().pending_turn_triggers.get(&0),
            Some(&GhostlyAttackTrigger::Brown)
        );
        // Still hidden until End of Turn reveal.
        let mid_view = to_client_state(&state, &state.players[0].id);
        assert!(mid_view.ghostly_attacks.as_ref().unwrap().queued_attacks.is_empty());

        reveal_and_replenish_for_player(&mut state, 0);
        let after = state.ghostly_attacks.as_ref().unwrap();
        assert_eq!(after.queued_attacks.get(&0), Some(&vec![initial_brown.clone()]));
        assert_ne!(after.brown_token.as_ref(), Some(&initial_brown));
        assert_eq!(after.red_token.as_ref(), Some(&initial_red));

        // Cross-round persistence: end_round preserves brown_token, red_token, and queued_attacks.
        let brown_after = after.brown_token.clone();
        let red_after = after.red_token.clone();
        end_round(&mut state);
        let next_round = state.ghostly_attacks.as_ref().unwrap();
        assert_eq!(next_round.brown_token, brown_after);
        assert_eq!(next_round.red_token, red_after);
        assert_eq!(next_round.queued_attacks.get(&0), Some(&vec![initial_brown.clone()]));
        assert!(next_round.pending_turn_triggers.is_empty());

        // Replace queued tokens with controlled test enemies:
        // - Thugs (reputation bonus +1, fame 2)
        // - Orc Summoners (summons a brown token)
        // - Prowlers (fame 2, defeated in RangedSiege)
        let thugs_tok = EnemyTokenId::from(format_enemy_token_id(ENEMY_THUGS_GRAY, 901));
        let summoner_tok = EnemyTokenId::from(format_enemy_token_id(ENEMY_ORC_SUMMONERS, 902));
        let prowlers_tok = EnemyTokenId::from(format_enemy_token_id(ENEMY_PROWLERS, 903));
        state.ghostly_attacks.as_mut().unwrap().queued_attacks.insert(
            0,
            vec![thugs_tok.clone(), summoner_tok.clone(), prowlers_tok.clone()],
        );
        state.round_phase = RoundPhase::PlayerTurns;
        state.current_player_index = 0;

        // Equip unit with Banner of Glory, BowPhaseFameTracking, and DuelingTarget.
        let unit_id = UnitInstanceId::from("unit_crossbowmen_0");
        state.players[0].units.push(PlayerUnit {
            instance_id: unit_id.clone(),
            unit_id: UnitId::from(UNIT_UTEM_CROSSBOWMEN),
            level: 2,
            state: UnitState::Ready,
            wounded: false,
            poisoned: false,
            used_resistance_this_combat: false,
            used_ability_indices: Vec::new(),
            mana_token: None,
        });
        state.players[0].attached_banners.push(BannerAttachment {
            unit_instance_id: unit_id.clone(),
            banner_id: CardId::from(CARD_BANNER_OF_GLORY),
            is_used_this_round: false,
        });
        state.players[0].hand = vec![CardId::from(CARD_SWIFTNESS)];
        for (i, die) in state.source.dice.iter_mut().enumerate() {
            die.color = if i == 0 { ManaColor::White } else { ManaColor::Blue };
            die.is_depleted = i != 0;
        }
        let fame_before = state.players[0].fame;
        let rep_before = state.players[0].reputation;

        assert!(maybe_trigger_for_turn_slot(&mut state, 0, true));
        apply_ok(
            &mut state,
            &mut undo,
            0,
            LegalAction::ResolveGhostlyAttack {
                decision: GhostlyAttackDecision::FullTurn,
            },
        );
        let combat = state.combat.as_ref().unwrap();
        assert_eq!(combat.combat_context, CombatContext::GhostlyAttack);
        assert!(combat.units_allowed && !combat.night_mana_rules && !combat.is_at_fortified_site);
        let combat_view = to_client_state(&state, &state.players[0].id);
        assert!(combat_view.combat.unwrap().is_ghostly_attack);

        // Attach BowPhaseFameTracking and DuelingTarget modifiers on enemy_2 (Prowlers).
        let p0_id = state.players[0].id.clone();
        state.active_modifiers.push(ActiveModifier {
            id: mk_types::ids::ModifierId::from("bow_test"),
            source: ModifierSource::Card {
                card_id: CardId::from(CARD_SWIFTNESS),
                player_id: p0_id.clone(),
            },
            duration: ModifierDuration::Combat,
            scope: ModifierScope::SelfScope,
            effect: ModifierEffect::BowPhaseFameTracking { fame_per_enemy: 2 },
            created_at_round: state.round,
            created_by_player_id: p0_id.clone(),
        });
        state.active_modifiers.push(ActiveModifier {
            id: mk_types::ids::ModifierId::from("duel_test"),
            source: ModifierSource::Skill {
                skill_id: SkillId::from(SKILL_ARYTHEA_BURNING_POWER),
                player_id: p0_id.clone(),
            },
            duration: ModifierDuration::Combat,
            scope: ModifierScope::SelfScope,
            effect: ModifierEffect::DuelingTarget {
                enemy_instance_id: "enemy_2".to_string(),
                attack_applied: false,
                unit_involved: false,
            },
            created_at_round: state.round,
            created_by_player_id: p0_id,
        });

        // Defeat Prowlers (enemy_2, Armor 3) in RangedSiege using powered Swiftness (Ranged 3).
        apply_ok(
            &mut state,
            &mut undo,
            0,
            LegalAction::PlayCardPowered {
                card_id: CardId::from(CARD_SWIFTNESS),
                hand_index: 0,
                mana_color: Some(BasicManaColor::White),
            },
        );
        // Also activate Utem Crossbowmen (Ranged Attack 2) to trigger BannerOfGlory fame hook.
        apply_ok(
            &mut state,
            &mut undo,
            0,
            LegalAction::ActivateUnit {
                unit_instance_id: unit_id,
                ability_index: 2,
            },
        );
        let prowler_attack_idx = state
            .combat
            .as_ref()
            .unwrap()
            .enemies
            .iter()
            .filter(|e| !e.is_defeated)
            .position(|e| e.instance_id.as_str() == "enemy_2")
            .unwrap();
        apply_ok(
            &mut state,
            &mut undo,
            0,
            LegalAction::SubsetSelect {
                index: prowler_attack_idx,
            },
        );
        apply_ok(&mut state, &mut undo, 0, LegalAction::SubsetConfirm);
        apply_ok(&mut state, &mut undo, 0, LegalAction::ResolveAttack);

        // RangedSiege -> Block (must skip BowPhaseFameTracking and resolve summons).
        apply_ok(&mut state, &mut undo, 0, LegalAction::EndCombatPhase);
        assert_eq!(state.combat.as_ref().unwrap().phase, CombatPhase::Block);
        assert_eq!(state.players[0].fame, fame_before);
        assert_eq!(state.combat.as_ref().unwrap().fame_gained, 0);

        // Capture any summoned token ID drawn from Orc Summoners.
        let summoned_tokens: Vec<EnemyTokenId> = state
            .combat
            .as_ref()
            .unwrap()
            .enemies
            .iter()
            .filter_map(|e| match &e.origin {
                CombatEnemyOrigin::Summoned { token_id, .. } => Some(token_id.clone()),
                _ => None,
            })
            .collect();
        assert!(!summoned_tokens.is_empty(), "Orc Summoners should summon in Block");

        // Block -> AssignDamage.
        apply_ok(&mut state, &mut undo, 0, LegalAction::EndCombatPhase);
        assert_eq!(state.combat.as_ref().unwrap().phase, CombatPhase::AssignDamage);

        // Assign all remaining unblocked damage to hero if any.
        loop {
            let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
            if legal.actions.contains(&LegalAction::EndCombatPhase) {
                break;
            }
            let assign = legal
                .actions
                .into_iter()
                .find(|a| matches!(a, LegalAction::AssignDamageToHero { .. }))
                .expect("expected AssignDamageToHero or EndCombatPhase");
            apply_legal_action(&mut state, &mut undo, 0, &assign, legal.epoch).unwrap();
        }

        // Exit AssignDamage: MUST end combat immediately (no Attack phase!) and checkpoint undo.
        apply_ok(&mut state, &mut undo, 0, LegalAction::EndCombatPhase);
        assert!(state.combat.is_none(), "GhostlyAttack must skip Attack phase and end combat");
        assert!(!undo.can_undo(), "AssignDamage exit in GhostlyAttack must be a Checkpoint");
        assert_eq!(state.players[0].fame, fame_before, "GhostlyAttack must award 0 Fame");
        assert_eq!(
            state.players[0].reputation, rep_before,
            "GhostlyAttack must not change reputation"
        );
        assert!(state.players[0].keepable_enemy_tokens.is_empty());

        // All ghostly tokens and summoned tokens must be returned to discard piles.
        assert!(state.enemy_tokens.gray_discard.contains(&thugs_tok));
        assert!(state.enemy_tokens.green_discard.contains(&summoner_tok));
        assert!(state.enemy_tokens.green_discard.contains(&prowlers_tok));
        for tok in summoned_tokens {
            assert!(
                state.enemy_tokens.brown_discard.contains(&tok),
                "summoned token {tok:?} should be discarded"
            );
        }
    }

    #[test]
    fn ghostly_full_turn_vs_limited_combat() {
        // Part A: FullTurn allows normal Source die, OncePerTurn skill, and EndTurn even when hand+deck empty.
        let (mut full_state, mut full_undo) = setup_ghostly_2p(31);
        full_state.players[0].skills = vec![
            SkillId::from(SKILL_ARYTHEA_BURNING_POWER),
            SkillId::from(SKILL_BRAEVALAR_THUNDERSTORM),
        ];
        full_state.players[0].hand = vec![CardId::from(CARD_SWIFTNESS)];
        full_state.players[0].deck.clear();
        for (i, die) in full_state.source.dice.iter_mut().enumerate() {
            die.color = if i == 0 { ManaColor::White } else { ManaColor::Blue };
            die.is_depleted = i != 0;
        }
        let tok = EnemyTokenId::from(format_enemy_token_id(ENEMY_PROWLERS, 10));
        full_state
            .ghostly_attacks
            .as_mut()
            .unwrap()
            .queued_attacks
            .insert(0, vec![tok.clone()]);
        assert!(maybe_trigger_for_turn_slot(&mut full_state, 0, false));
        apply_ok(
            &mut full_state,
            &mut full_undo,
            0,
            LegalAction::ResolveGhostlyAttack {
                decision: GhostlyAttackDecision::FullTurn,
            },
        );
        assert_eq!(source_dice_allowance(&full_state, 0), 1);
        let full_legal = enumerate_legal_actions_with_undo(&full_state, 0, &full_undo);
        assert!(full_legal.actions.contains(&LegalAction::UseSkill {
            skill_id: SkillId::from(SKILL_ARYTHEA_BURNING_POWER),
        }));
        apply_ok(
            &mut full_state,
            &mut full_undo,
            0,
            LegalAction::PlayCardPowered {
                card_id: CardId::from(CARD_SWIFTNESS),
                hand_index: 0,
                mana_color: Some(BasicManaColor::White),
            },
        );
        apply_ok(&mut full_state, &mut full_undo, 0, LegalAction::SubsetSelect { index: 0 });
        apply_ok(&mut full_state, &mut full_undo, 0, LegalAction::ResolveAttack);
        apply_ok(&mut full_state, &mut full_undo, 0, LegalAction::EndCombatPhase);
        assert!(full_state.combat.is_none());
        assert!(full_state.players[0].hand.is_empty() && full_state.players[0].deck.is_empty());
        let post_legal = enumerate_legal_actions_with_undo(&full_state, 0, &full_undo);
        assert!(
            post_legal.actions.contains(&LegalAction::EndTurn),
            "FullTurn defender with emptied hand+deck must get EndTurn, not ForfeitTurn; got {:?}",
            post_legal.actions
        );
        assert!(!post_legal.actions.contains(&LegalAction::ForfeitTurn));
        apply_ok(&mut full_state, &mut full_undo, 0, LegalAction::EndTurn);
        assert!(full_state.pending_ghostly_attack.is_none());

        // Part B: LimitedCombat restricts Source die, OncePerTurn skills, and extra turns, then starts regular turn.
        let (mut lim_state, mut lim_undo) = setup_ghostly_2p(32);
        lim_state.players[0].skills = vec![
            SkillId::from(SKILL_ARYTHEA_BURNING_POWER), // OncePerTurn
            SkillId::from(SKILL_BRAEVALAR_THUNDERSTORM), // OncePerRound
        ];
        lim_state.players[0].selected_tactic = Some(TacticId::from(TACTIC_THE_RIGHT_MOMENT));
        lim_state.players[0].hand = vec![
            CardId::from(CARD_MANA_DRAW),
            CardId::from(CARD_SPACE_BENDING),
            CardId::from(CARD_MARCH),
        ];
        lim_state.players[0].deck = vec![CardId::from(CARD_SWIFTNESS)];
        lim_state.source.dice[0].color = ManaColor::Blue;
        lim_state.source.dice[0].is_depleted = false;
        let tok2 = EnemyTokenId::from(format_enemy_token_id(ENEMY_DIGGERS, 11));
        lim_state
            .ghostly_attacks
            .as_mut()
            .unwrap()
            .queued_attacks
            .insert(0, vec![tok2]);
        assert!(maybe_trigger_for_turn_slot(&mut lim_state, 0, false));
        apply_ok(
            &mut lim_state,
            &mut lim_undo,
            0,
            LegalAction::ResolveGhostlyAttack {
                decision: GhostlyAttackDecision::LimitedCombat,
            },
        );
        assert_eq!(source_dice_allowance(&lim_state, 0), 0);
        let lim_legal = enumerate_legal_actions_with_undo(&lim_state, 0, &lim_undo);
        assert!(
            !lim_legal.actions.contains(&LegalAction::UseSkill {
                skill_id: SkillId::from(SKILL_ARYTHEA_BURNING_POWER),
            }),
            "OncePerTurn skill must be blocked in LimitedCombat"
        );
        assert!(
            lim_legal.actions.contains(&LegalAction::UseSkill {
                skill_id: SkillId::from(SKILL_BRAEVALAR_THUNDERSTORM),
            }),
            "OncePerRound skill must remain usable in LimitedCombat"
        );
        assert!(!lim_legal.actions.contains(&LegalAction::ActivateTactic));
        assert!(!lim_legal.actions.iter().any(|a| matches!(
            a,
            LegalAction::PlayCardBasic { card_id, .. }
                | LegalAction::PlayCardPowered { card_id, .. }
                if card_id.as_str() == CARD_SPACE_BENDING
        )));

        // Mana Draw grants ExtraSourceDie so player can take a Source die despite base allowance 0.
        apply_ok(
            &mut lim_state,
            &mut lim_undo,
            0,
            LegalAction::PlayCardBasic {
                card_id: CardId::from(CARD_MANA_DRAW),
                hand_index: 0,
            },
        );
        assert_eq!(source_dice_allowance(&lim_state, 0), 1);

        // End RangedSiege -> Block -> AssignDamage -> finish combat.
        apply_ok(&mut lim_state, &mut lim_undo, 0, LegalAction::EndCombatPhase);
        apply_ok(&mut lim_state, &mut lim_undo, 0, LegalAction::EndCombatPhase);
        apply_ok(&mut lim_state, &mut lim_undo, 0, LegalAction::EndCombatPhase);
        assert!(lim_state.combat.is_none());
        assert!(lim_state.pending_ghostly_attack.is_none());
        assert!(!lim_state.players[0]
            .flags
            .contains(PlayerFlags::IS_OUT_OF_TURN_LIMITED_COMBAT));
        assert!(lim_state.players[0].play_area.is_empty());
        assert!(lim_state.players[0].used_die_ids.is_empty());
        // Did NOT draw during LimitedCombat cleanup (extra cards in hand are Diggers' Wounds).
        assert_eq!(lim_state.players[0].deck, vec![CardId::from(CARD_SWIFTNESS)]);
        assert_eq!(
            lim_state.players[0]
                .hand
                .iter()
                .filter(|c| c.as_str() != CARD_WOUND)
                .count(),
            2
        );
        assert!(lim_state.players[0]
            .hand
            .iter()
            .any(|c| c.as_str() == CARD_WOUND));
        // Entered regular turn with normal Source die allowance.
        assert_eq!(lim_state.current_player_index, 0);
        assert_eq!(source_dice_allowance(&lim_state, 0), 1);
    }

    #[test]
    fn ghostly_flipped_token_forces_limited_combat_then_skips_turn() {
        let (mut state, mut undo) = setup_ghostly_2p(41);
        state.players[0].flags.insert(PlayerFlags::ROUND_ORDER_TOKEN_FLIPPED);
        state.players[0].hand = vec![CardId::from(CARD_SWIFTNESS)];
        state.players[0].deck = vec![CardId::from(CARD_MARCH)];
        let tok = EnemyTokenId::from(format_enemy_token_id(ENEMY_PROWLERS, 12));
        state
            .ghostly_attacks
            .as_mut()
            .unwrap()
            .queued_attacks
            .insert(0, vec![tok]);
        // Pretend turn advancement lands on P0's slot (index 0) while P0's token is flipped.
        state.current_player_index = 0;
        assert!(maybe_trigger_for_turn_slot(&mut state, 0, false));

        let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
        assert_eq!(
            legal.actions,
            vec![LegalAction::ResolveGhostlyAttack {
                decision: GhostlyAttackDecision::LimitedCombat,
            }]
        );
        // Reject FullTurn directly.
        assert!(apply_resolve_ghostly_attack(&mut state, 0, GhostlyAttackDecision::FullTurn).is_err());

        apply_ok(
            &mut state,
            &mut undo,
            0,
            LegalAction::ResolveGhostlyAttack {
                decision: GhostlyAttackDecision::LimitedCombat,
            },
        );
        // Exit RangedSiege -> Block -> AssignDamage.
        apply_ok(&mut state, &mut undo, 0, LegalAction::EndCombatPhase);
        apply_ok(&mut state, &mut undo, 0, LegalAction::EndCombatPhase);
        apply_ok(&mut state, &mut undo, 0, LegalAction::EndCombatPhase);

        // Flipped regular turn must be skipped, clearing the flag without drawing, advancing to P1.
        assert!(!state.players[0]
            .flags
            .contains(PlayerFlags::ROUND_ORDER_TOKEN_FLIPPED));
        assert_eq!(state.players[0].deck.len(), 1);
        assert_eq!(state.current_player_index, 1);
    }

    #[test]
    fn ghostly_mid_turn_level_up_triggers_without_breaking_undo() {
        let (mut state, mut undo) = setup_ghostly_2p(51);
        state.players[0].fame = 7; // 1 fame away from Level 3
        state.players[0].level = 2;
        state.players[1].level = 1;
        let before_brown = state.ghostly_attacks.as_ref().unwrap().brown_token.clone();

        undo.save(&state);
        state.players[0].fame = 8;
        process_level_ups_pub(&mut state, 0);
        assert_eq!(
            state.ghostly_attacks.as_ref().unwrap().pending_turn_triggers.get(&0),
            Some(&GhostlyAttackTrigger::Brown)
        );
        // Token not yet revealed or replaced before End of Turn.
        assert_eq!(state.ghostly_attacks.as_ref().unwrap().brown_token, before_brown);
        assert!(state.ghostly_attacks.as_ref().unwrap().queued_attacks.is_empty());

        // Undo reverts the pending turn trigger cleanly.
        assert!(undo.restore_preserving_epoch(&mut state));
        assert!(state
            .ghostly_attacks
            .as_ref()
            .unwrap()
            .pending_turn_triggers
            .is_empty());

        // Multiple level-ups in the same turn keep the max trigger without double-triggering.
        state.players[0].fame = 15; // Level 4 vs P1 Level 1 -> Red
        process_level_ups_pub(&mut state, 0);
        assert_eq!(
            state.ghostly_attacks.as_ref().unwrap().pending_turn_triggers.get(&0),
            Some(&GhostlyAttackTrigger::Red)
        );
        reveal_and_replenish_for_player(&mut state, 0);
        assert_eq!(
            state.ghostly_attacks.as_ref().unwrap().queued_attacks[&0].len(),
            1
        );
    }
}
