//! Team relationship helpers for 4-player 2v2 Team Game mode (`#445`).
//!
//! Centralizes team assignment validation, teammate/ally predicates, PvP
//! eligibility, and concede opponent lookup so movement, combat, commerce,
//! skills, modifiers, and scoring share one source of truth.

use mk_types::enums::Team;
use mk_types::ids::PlayerId;
use mk_types::state::GameState;

/// Default alternating 2v2 team assignment for 4 seated players.
pub const DEFAULT_2V2_TEAMS: [Team; 4] = [Team::TeamA, Team::TeamB, Team::TeamA, Team::TeamB];

/// Return `true` iff `teams` has exactly 4 entries split 2 `TeamA` and 2 `TeamB`.
pub fn is_balanced_2v2(teams: &[Team]) -> bool {
    if teams.len() != 4 {
        return false;
    }
    let team_a_count = teams.iter().filter(|&&t| t == Team::TeamA).count();
    let team_b_count = teams.iter().filter(|&&t| t == Team::TeamB).count();
    team_a_count == 2 && team_b_count == 2
}

/// Return the assigned [`Team`] of `player_id`, if any.
pub fn player_team(state: &GameState, player_id: &PlayerId) -> Option<Team> {
    state
        .players
        .iter()
        .find(|p| p.id == *player_id)
        .and_then(|p| p.team)
}

/// Map a player's assigned [`Team`] to index `0` (`TeamA`) or `1` (`TeamB`),
/// falling back to [`DEFAULT_2V2_TEAMS`] by seat index when unassigned.
pub fn team_slot(player: &mk_types::state::PlayerState, player_idx: usize) -> usize {
    match player
        .team
        .unwrap_or(DEFAULT_2V2_TEAMS[player_idx % DEFAULT_2V2_TEAMS.len()])
    {
        Team::TeamA => 0,
        Team::TeamB => 1,
    }
}

/// Return `true` when `a` and `b` are distinct teammates on the same team in a team scenario.
pub fn are_teammates(state: &GameState, a: &PlayerId, b: &PlayerId) -> bool {
    a != b
        && state.scenario_config.teams_enabled
        && player_team(state, a)
            .zip(player_team(state, b))
            .is_some_and(|(ta, tb)| ta == tb)
}

/// Return `true` when `a` and `b` are distinct allies (same 2v2 team, or a cooperative scenario).
pub fn are_allies(state: &GameState, a: &PlayerId, b: &PlayerId) -> bool {
    are_teammates(state, a, b)
        || (a != b
            && state.players.len() > 1
            && mk_data::scenarios::is_cooperative_scenario(&state.scenario_config))
}

/// Return `true` when `a` may engage `b` in PvP under scenario and team rules.
pub fn can_pvp(state: &GameState, a: &PlayerId, b: &PlayerId) -> bool {
    a != b && state.scenario_config.pvp_enabled && !are_teammates(state, a, b)
}

/// Resolve the winning opposing team and its first representative player ID when
/// `conceding_player_idx` concedes a 2v2 team game.
pub fn opposing_team_on_concede(
    state: &GameState,
    conceding_player_idx: usize,
) -> Option<(Team, PlayerId)> {
    if !state.scenario_config.teams_enabled {
        return None;
    }
    let conceding = state.players.get(conceding_player_idx)?;
    let opposing_team = conceding.team?.opponent();
    let winner = state
        .players
        .iter()
        .find(|p| p.team == Some(opposing_team))?;
    Some((opposing_team, winner.id.clone()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use mk_data::scenarios::{
        full_conquest_4p, full_conquest_4p_teams, full_cooperation_2p, SCENARIO_FULL_CONQUEST_4P,
        SCENARIO_FULL_CONQUEST_4P_TEAMS, SCENARIO_FULL_COOPERATION_2P,
    };
    use mk_types::enums::Hero;

    const HEROES_4: [Hero; 4] = [Hero::Arythea, Hero::Tovak, Hero::Goldyx, Hero::Norowas];

    #[test]
    fn balanced_2v2_validation() {
        assert!(is_balanced_2v2(&DEFAULT_2V2_TEAMS));
        assert!(is_balanced_2v2(&[
            Team::TeamA,
            Team::TeamA,
            Team::TeamB,
            Team::TeamB
        ]));
        assert!(!is_balanced_2v2(&[
            Team::TeamA,
            Team::TeamA,
            Team::TeamA,
            Team::TeamB
        ]));
        assert!(!is_balanced_2v2(&[Team::TeamA, Team::TeamB]));
        assert!(!is_balanced_2v2(&[]));
    }

    #[test]
    fn team_relationship_predicates() {
        let state = crate::setup::try_create_multiplayer_game_with_teams(
            42,
            &HEROES_4,
            Some(&[Team::TeamA, Team::TeamA, Team::TeamB, Team::TeamB]),
            full_conquest_4p_teams(),
            SCENARIO_FULL_CONQUEST_4P_TEAMS,
        )
        .unwrap();

        let p0 = PlayerId::from("player_0");
        let p1 = PlayerId::from("player_1");
        let p2 = PlayerId::from("player_2");
        let p3 = PlayerId::from("player_3");

        assert_eq!(player_team(&state, &p0), Some(Team::TeamA));
        assert_eq!(player_team(&state, &p2), Some(Team::TeamB));

        assert!(!are_teammates(&state, &p0, &p0));
        assert!(are_teammates(&state, &p0, &p1));
        assert!(are_teammates(&state, &p2, &p3));
        assert!(!are_teammates(&state, &p0, &p2));

        assert!(are_allies(&state, &p0, &p1));
        assert!(!are_allies(&state, &p0, &p2));

        assert!(!can_pvp(&state, &p0, &p0));
        assert!(!can_pvp(&state, &p0, &p1));
        assert!(can_pvp(&state, &p0, &p2));
        assert!(can_pvp(&state, &p2, &p1));

        assert_eq!(
            opposing_team_on_concede(&state, 0),
            Some((Team::TeamB, p2.clone()))
        );
        assert_eq!(
            opposing_team_on_concede(&state, 3),
            Some((Team::TeamA, p0.clone()))
        );
    }

    #[test]
    fn non_team_coop_and_ffa_predicates() {
        let coop = crate::setup::create_multiplayer_game(
            42,
            &HEROES_4[..2],
            full_cooperation_2p(),
            SCENARIO_FULL_COOPERATION_2P,
        );
        let p0 = PlayerId::from("player_0");
        let p1 = PlayerId::from("player_1");
        assert!(!are_teammates(&coop, &p0, &p1));
        assert!(are_allies(&coop, &p0, &p1));
        assert!(!can_pvp(&coop, &p0, &p1));
        assert_eq!(opposing_team_on_concede(&coop, 0), None);

        let ffa = crate::setup::create_multiplayer_game(
            42,
            &HEROES_4,
            full_conquest_4p(),
            SCENARIO_FULL_CONQUEST_4P,
        );
        assert!(!are_teammates(&ffa, &p0, &p1));
        assert!(!are_allies(&ffa, &p0, &p1));
        assert!(can_pvp(&ffa, &p0, &p1));
        assert_eq!(opposing_team_on_concede(&ffa, 0), None);
    }

    #[test]
    fn team_slot_maps_explicit_and_fallback_assignments() {
        let mut state = crate::setup::try_create_multiplayer_game_with_teams(
            42,
            &HEROES_4,
            Some(&[Team::TeamB, Team::TeamA, Team::TeamB, Team::TeamA]),
            full_conquest_4p_teams(),
            SCENARIO_FULL_CONQUEST_4P_TEAMS,
        )
        .unwrap();

        assert_eq!(team_slot(&state.players[0], 0), 1);
        assert_eq!(team_slot(&state.players[1], 1), 0);
        assert_eq!(team_slot(&state.players[2], 2), 1);
        assert_eq!(team_slot(&state.players[3], 3), 0);

        for player in &mut state.players {
            player.team = None;
        }
        assert_eq!(
            (0..4)
                .map(|i| team_slot(&state.players[i], i))
                .collect::<Vec<_>>(),
            vec![0, 1, 0, 1]
        );
    }
}
