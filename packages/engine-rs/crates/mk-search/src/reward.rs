//! Edge reward and turn-boundary computation for `mk-search`.
//!
//! Mirrors `mk-env`'s `step_batch` turn-boundary formula and Python `RewardConfig`
//! so MCTS Bellman backups match the critic's value scale without double-counting
//! terminal scores.

use mk_data::cards::CARD_WOUND;
use mk_engine::scoring::{
    calculate_solo_live_score, count_player_cards_and_wounds, SoloLiveScore,
};
use mk_types::state::GameState;

use crate::config::SearchRewardConfig;

/// Lightweight pre-step metrics cached per tree node to avoid redundant full-state scans.
#[derive(Debug, Clone, Copy)]
pub struct RewardSnapshot {
    pub live_score: SoloLiveScore,
    pub fame: i32,
    pub hand_wounds: i32,
    pub wound_potential: f32,
    pub scenario_end_triggered: bool,
    pub turn_number: u32,
    pub round: u32,
    pub terminal: bool,
}

impl RewardSnapshot {
    /// Capture reward-relevant scalars from `state` for `players[0]`.
    pub fn capture(state: &GameState, reward_config: &SearchRewardConfig, terminal: bool) -> Self {
        let live_score = if reward_config.needs_live_score() {
            calculate_solo_live_score(state)
        } else {
            SoloLiveScore::default()
        };
        let (fame, hand_wounds, wound_potential) = match state.players.first() {
            Some(player) => {
                let hand_wounds = if reward_config.wound_delta_penalty != 0.0 {
                    count_hand_wounds(player)
                } else {
                    0
                };
                let wound_potential = if reward_config.wound_shaping_k != 0.0 {
                    compute_wound_potential(player, reward_config.wound_shaping_k)
                } else {
                    0.0
                };
                (player.fame, hand_wounds, wound_potential)
            }
            None => (0, 0, 0.0),
        };
        Self {
            live_score,
            fame,
            hand_wounds,
            wound_potential,
            scenario_end_triggered: state.scenario_end_triggered,
            turn_number: state.turn_number,
            round: state.round,
            terminal,
        }
    }
}

/// Output of transitioning from `parent` to `child`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct EdgeTransition {
    pub reward: f32,
    pub is_turn_boundary: bool,
}

/// Compute edge reward and canonical turn-boundary flag between `before` and `after`.
///
/// Terminal nodes always bootstrap `0.0`; all step and natural-terminal rewards live
/// on the incoming edge, avoiding double-counting with `calculate_final_scores`.
pub fn compute_edge_transition(
    before: &RewardSnapshot,
    after: &RewardSnapshot,
    child_state: &GameState,
    reward_config: &SearchRewardConfig,
    gamma_turn: f32,
    gamma_intra: f32,
) -> EdgeTransition {
    // Canonical turn-boundary formula matching `mk-env/src/lib.rs`:
    let is_turn_boundary = after.turn_number != before.turn_number
        || after.round != before.round
        || (after.terminal && !before.terminal);

    let mut reward = reward_config.step_penalty;

    if reward_config.game_score_delta_scale != 0.0 {
        let delta = after.live_score.total_score - before.live_score.total_score;
        reward += reward_config.game_score_delta_scale * delta as f32;
    }

    if reward_config.fame_delta_scale != 0.0 {
        let delta = after.fame - before.fame;
        reward += reward_config.fame_delta_scale * delta as f32;
    }

    if reward_config.achievement_delta_scale != 0.0 {
        let delta = after.live_score.achievement_points_no_wounds
            - before.live_score.achievement_points_no_wounds;
        reward += reward_config.achievement_delta_scale * delta as f32;
    }

    if reward_config.objective_delta_scale != 0.0 {
        let delta = after.live_score.objective_points - before.live_score.objective_points;
        reward += reward_config.objective_delta_scale * delta as f32;
    }

    if reward_config.wound_delta_penalty != 0.0 {
        let delta = after.hand_wounds - before.hand_wounds;
        reward += reward_config.wound_delta_penalty * delta as f32;
    }

    if reward_config.wound_shaping_k != 0.0 {
        let gamma_edge = if is_turn_boundary {
            gamma_turn
        } else {
            gamma_intra
        };
        reward += gamma_edge * after.wound_potential - before.wound_potential;
    }

    if reward_config.scenario_trigger_bonus != 0.0
        && after.scenario_end_triggered
        && !before.scenario_end_triggered
    {
        reward += reward_config.scenario_trigger_bonus;
    }

    if after.terminal && !before.terminal {
        if reward_config.terminal_end_bonus != 0.0 {
            reward += reward_config.terminal_end_bonus;
        }
        if reward_config.terminal_fame_scale != 0.0 {
            reward += reward_config.terminal_fame_scale * after.fame as f32;
        }
        if reward_config.cards_remaining_bonus != 0.0 {
            if let Some(player) = child_state.players.first() {
                let non_wounds = player
                    .hand
                    .iter()
                    .filter(|c| c.as_str() != CARD_WOUND)
                    .count() as f32;
                reward += reward_config.cards_remaining_bonus * non_wounds;
            }
        }
    }

    EdgeTransition {
        reward,
        is_turn_boundary,
    }
}

fn count_hand_wounds(player: &mk_types::state::PlayerState) -> i32 {
    player
        .hand
        .iter()
        .filter(|c| c.as_str() == CARD_WOUND)
        .count() as i32
}

// WHY: Delegate to `mk_engine::scoring::count_player_cards_and_wounds` so search shaping stays
// in exact parity with `mk-env`, `mk-python`, `mk-features`, and official scoring.
fn compute_wound_potential(player: &mk_types::state::PlayerState, wound_shaping_k: f32) -> f32 {
    let (total_cards, wounds) = count_player_cards_and_wounds(player);
    let total_cards = total_cards.max(1);
    let ratio = wounds as f32 / total_cards as f32;
    -wound_shaping_k * ratio * ratio
}

#[cfg(test)]
mod tests {
    use super::*;
    use mk_data::cards::CARD_MARCH;
    use mk_engine::setup::create_solo_game;
    use mk_types::enums::Hero;
    use mk_types::ids::CardId;

    #[test]
    fn official_score_reward_tracks_fame_and_wounds_without_double_counting() {
        let mut state = create_solo_game(42, Hero::Arythea);
        let cfg = SearchRewardConfig::official_score();
        let score_before = calculate_solo_live_score(&state).total_score;
        let before = RewardSnapshot::capture(&state, &cfg, false);

        // Gain +5 fame and 1 wound (-2 in official solo scoring)
        state.players[0].fame += 5;
        state.players[0].hand.push(CardId::from(CARD_WOUND));
        let score_after = calculate_solo_live_score(&state).total_score;
        let after = RewardSnapshot::capture(&state, &cfg, false);

        let tr = compute_edge_transition(&before, &after, &state, &cfg, 0.99, 1.0);
        assert!(!tr.is_turn_boundary);
        let expected_delta = (score_after - score_before) as f32;
        assert_ne!(
            expected_delta, 0.0,
            "independent official score delta must be nonzero"
        );
        assert!((tr.reward - expected_delta).abs() < 1e-6);
    }

    #[test]
    fn custom_combat_drill_rewards_fire_on_terminal_and_turn_boundary() {
        let mut state = create_solo_game(7, Hero::Tovak);
        state.players[0].hand = vec![
            CardId::from(CARD_MARCH),
            CardId::from(CARD_MARCH),
            CardId::from(CARD_WOUND),
        ];
        let cfg = SearchRewardConfig {
            fame_delta_scale: 1.0,
            wound_delta_penalty: -2.0,
            step_penalty: -0.1,
            scenario_trigger_bonus: 5.0,
            cards_remaining_bonus: 0.5,
            terminal_end_bonus: 3.0,
            terminal_fame_scale: 0.2,
            ..SearchRewardConfig::zero()
        };
        let before = RewardSnapshot::capture(&state, &cfg, false);

        state.players[0].fame += 4;
        state.players[0].hand.push(CardId::from(CARD_WOUND));
        state.scenario_end_triggered = true;
        state.game_ended = true;
        let after = RewardSnapshot::capture(&state, &cfg, true);

        let tr = compute_edge_transition(&before, &after, &state, &cfg, 0.99, 1.0);
        assert!(tr.is_turn_boundary);
        // -0.1 (step) + 4.0 (fame) - 2.0 (1 new wound) + 5.0 (scenario trigger)
        // + 3.0 (terminal_end) + 0.8 (0.2 * 4 fame) + 1.0 (2 non-wound cards * 0.5) = 11.7
        assert!((tr.reward - 11.7).abs() < 1e-5, "got {}", tr.reward);
    }

    #[test]
    fn wound_potential_covers_all_owned_card_zones_without_double_counting_mysterious_box() {
        use mk_data::cards::{CARD_BANNER_OF_COURAGE, CARD_MYSTERIOUS_BOX, CARD_RAGE};
        use mk_types::ids::UnitInstanceId;
        use mk_types::state::BannerAttachment;

        const FIXTURE_UNIT_BANNER: &str = "unit_0";
        const FIXTURE_UNIT_BOX: &str = "unit_box";

        let mut state = create_solo_game(11, Hero::Arythea);
        let p = &mut state.players[0];
        p.hand = vec![
            CardId::from(CARD_MARCH),
            CardId::from(CARD_RAGE),
            CardId::from(CARD_WOUND),
        ];
        p.deck = vec![CardId::from(CARD_BANNER_OF_COURAGE)];
        p.discard.clear();
        p.play_area.clear();
        p.attached_banners.clear();
        p.tactic_state.sparing_power_stored.clear();
        p.time_bending_set_aside_cards.clear();

        let base = compute_wound_potential(p, 10.0);
        // 1 wound / 4 cards = 0.25 -> -10 * 0.0625 = -0.625
        assert!((base - (-0.625)).abs() < 1e-6, "got {base}");

        // Move non-wound to play_area -> unchanged.
        let moved = p.hand.remove(0);
        p.play_area.push(moved);
        assert!(
            (compute_wound_potential(p, 10.0) - base).abs() < 1e-6,
            "moving non-wound to play_area must not change wound_potential"
        );

        // Move wound to time_bending_set_aside_cards, banner to attached_banners,
        // non-wound to sparing_power_stored -> still 1 wound / 4 cards.
        let wound = p.hand.remove(1);
        p.time_bending_set_aside_cards.push(wound);
        let banner = p.deck.remove(0);
        p.attached_banners.push(BannerAttachment {
            unit_instance_id: UnitInstanceId::from(FIXTURE_UNIT_BANNER),
            banner_id: banner,
            is_used_this_round: false,
        });
        let stored = p.hand.remove(0);
        p.tactic_state.sparing_power_stored.push(stored);
        assert!(
            (compute_wound_potential(p, 10.0) - base).abs() < 1e-6,
            "moving cards across owned zones must preserve wound_potential"
        );

        // Physical Mysterious Box in play_area + temporary attachment counts as 1 card (total = 5).
        p.play_area.push(CardId::from(CARD_MYSTERIOUS_BOX));
        p.attached_banners.push(BannerAttachment {
            unit_instance_id: UnitInstanceId::from(FIXTURE_UNIT_BOX),
            banner_id: CardId::from(CARD_MYSTERIOUS_BOX),
            is_used_this_round: false,
        });
        let expected_with_box = -10.0 * (1.0f32 / 5.0f32).powi(2);
        assert!(
            (compute_wound_potential(p, 10.0) - expected_with_box).abs() < 1e-6,
            "Mysterious Box must not double-count; got {}",
            compute_wound_potential(p, 10.0)
        );
    }
}
