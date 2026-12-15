//! General Volkare army creation, recruitment, reveal, elimination, and client projection.

use mk_data::pile_helpers::TokenPileStore;
use mk_data::volkare_army::get_volkare_army_counts;
use mk_types::client_state::ClientVolkareArmy;
use mk_types::enums::EnemyColor;
use mk_types::ids::EnemyTokenId;
use mk_types::rng::RngState;
use mk_types::state::{EnemyTokenPiles, HexEnemy, VolkareArmyState};

/// Create Volkare's army for `level` (`>= 4`), drawing tokens in canonical
/// `White -> Gray -> Red -> Green` order from `enemy_tokens`.
///
/// Tokens start face down when `face_up` is `false`. If a color's draw and discard
/// piles are completely exhausted, remaining draws for that color are skipped without
/// panicking so subsequent colors still draw normally.
pub fn create_volkare_army(
    level: u32,
    face_up: bool,
    enemy_tokens: &mut EnemyTokenPiles,
    rng: &mut RngState,
) -> VolkareArmyState {
    let counts = get_volkare_army_counts(level);
    let capacity: usize = counts
        .by_color()
        .into_iter()
        .map(|(color, count)| {
            let (draw, discard) = enemy_tokens.piles_mut(color);
            usize::try_from(count)
                .unwrap_or(usize::MAX)
                .min(draw.len().saturating_add(discard.len()))
        })
        .sum();
    let mut tokens = Vec::with_capacity(capacity);

    for (color, count) in counts.by_color() {
        for _ in 0..count {
            let Some(token_id) = enemy_tokens.draw_token(color, rng) else {
                break;
            };
            tokens.push(HexEnemy {
                token_id,
                color,
                is_revealed: face_up,
            });
        }
    }

    VolkareArmyState { level, tokens }
}

/// Draw a single enemy token of `color` and append it to Volkare's army.
///
/// Returns `None` without modifying `army` if both draw and discard piles for `color`
/// are empty.
pub fn add_volkare_army_token(
    army: &mut VolkareArmyState,
    color: EnemyColor,
    face_up: bool,
    enemy_tokens: &mut EnemyTokenPiles,
    rng: &mut RngState,
) -> Option<EnemyTokenId> {
    let token_id = enemy_tokens.draw_token(color, rng)?;
    army.tokens.push(HexEnemy {
        token_id: token_id.clone(),
        color,
        is_revealed: face_up,
    });
    Some(token_id)
}

/// Reveal all tokens in Volkare's army.
///
/// Returns `true` iff at least one token transitioned from face-down to revealed.
pub fn reveal_all_volkare_tokens(army: &mut VolkareArmyState) -> bool {
    let mut revealed_any = false;
    for token in &mut army.tokens {
        if !token.is_revealed {
            token.is_revealed = true;
            revealed_any = true;
        }
    }
    revealed_any
}

/// Reveal a single token in Volkare's army by index.
///
/// Returns `false` if `index` is out of bounds or the token is already revealed.
pub fn reveal_volkare_token(army: &mut VolkareArmyState, index: usize) -> bool {
    let Some(token) = army.tokens.get_mut(index) else {
        return false;
    };
    if token.is_revealed {
        return false;
    }
    token.is_revealed = true;
    true
}

/// Remove defeated tokens from Volkare's army one-for-one by exact `EnemyTokenId`
/// and discard each removed token to its color discard pile.
///
/// Returns the removed `(EnemyTokenId, EnemyColor)` pairs in removal order.
pub fn eliminate_volkare_tokens(
    army: &mut VolkareArmyState,
    defeated_token_ids: &[EnemyTokenId],
    enemy_tokens: &mut EnemyTokenPiles,
) -> Vec<(EnemyTokenId, EnemyColor)> {
    crate::combat::remove_and_discard_enemy_tokens(
        &mut army.tokens,
        enemy_tokens,
        defeated_token_ids,
    )
}

/// Project `VolkareArmyState` to its client-visible view, redacting `token_id` to
/// `None` for any unrevealed token.
pub fn to_client_volkare_army(army: &VolkareArmyState) -> ClientVolkareArmy {
    ClientVolkareArmy {
        level: army.level,
        tokens: army
            .tokens
            .iter()
            .map(crate::client_state::to_client_hex_enemy)
            .collect(),
        is_defeated: army.is_defeated(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mk_data::enemies::ENEMY_PROWLERS;
    use mk_data::enemy_piles::{create_enemy_token_piles, format_enemy_token_id};
    use mk_types::enums::Hero;
    use mk_types::state::{VolkareMovementMode, VolkareState};

    use crate::setup::create_solo_game;
    use crate::volkare::spawn_volkare;

    #[test]
    fn create_volkare_army_draws_face_down_in_canonical_color_order_deterministically() {
        let mut rng_a = RngState::new(42);
        let mut piles_a = create_enemy_token_piles(&mut rng_a);
        let mut rng_b = RngState::new(42);
        let mut piles_b = create_enemy_token_piles(&mut rng_b);

        let army_a = create_volkare_army(8, false, &mut piles_a, &mut rng_a);
        let army_b = create_volkare_army(8, false, &mut piles_b, &mut rng_b);

        assert_eq!(army_a, army_b);
        assert_eq!(rng_a, rng_b);
        assert_eq!(army_a.level, 8);
        assert_eq!(army_a.remaining_count(), 6);
        assert_eq!(army_a.unrevealed_count(), 6);
        assert!(!army_a.is_defeated());

        let colors: Vec<EnemyColor> = army_a.tokens.iter().map(|t| t.color).collect();
        assert_eq!(
            colors,
            vec![
                EnemyColor::White,
                EnemyColor::Gray,
                EnemyColor::Red,
                EnemyColor::Red,
                EnemyColor::Green,
                EnemyColor::Green,
            ]
        );
        assert!(army_a.tokens.iter().all(|t| !t.is_revealed));
        assert_eq!(piles_a.white_draw.len(), 19);
        assert_eq!(piles_a.gray_draw.len(), 14);
        assert_eq!(piles_a.red_draw.len(), 20);
        assert_eq!(piles_a.green_draw.len(), 38);
    }

    #[test]
    fn create_volkare_army_face_up_and_high_level_beyond_max_hex_enemies() {
        let mut rng = RngState::new(7);
        let mut piles = create_enemy_token_piles(&mut rng);

        // Level 50 requires (8 White, 0 Gray, 8 Red, 26 Green) = 42 tokens (> MAX_HEX_ENEMIES = 8).
        let army = create_volkare_army(50, true, &mut piles, &mut rng);
        assert_eq!(army.level, 50);
        assert_eq!(army.remaining_count(), 42);
        assert_eq!(army.unrevealed_count(), 0);
        assert!(!army.is_defeated());
        assert_eq!(
            army.tokens.iter().filter(|t| t.color == EnemyColor::White).count(),
            8
        );
        assert_eq!(
            army.tokens.iter().filter(|t| t.color == EnemyColor::Gray).count(),
            0
        );
        assert_eq!(
            army.tokens.iter().filter(|t| t.color == EnemyColor::Red).count(),
            8
        );
        assert_eq!(
            army.tokens.iter().filter(|t| t.color == EnemyColor::Green).count(),
            26
        );
    }

    #[test]
    fn create_volkare_army_handles_pile_exhaustion_without_skipping_later_colors() {
        let mut rng = RngState::new(99);
        let mut piles = create_enemy_token_piles(&mut rng);

        // Pre-deplete White to 1 token and Gray to 0 tokens (both draw and discard empty).
        piles.white_draw.truncate(1);
        piles.gray_draw.clear();

        // Level 15 requests (2 White, 1 Gray, 3 Red, 6 Green).
        let army = create_volkare_army(15, false, &mut piles, &mut rng);
        assert_eq!(army.level, 15);
        assert_eq!(
            army.tokens.iter().filter(|t| t.color == EnemyColor::White).count(),
            1,
            "White should draw the single remaining token and stop"
        );
        assert_eq!(
            army.tokens.iter().filter(|t| t.color == EnemyColor::Gray).count(),
            0,
            "Exhausted Gray pile must not panic"
        );
        assert_eq!(
            army.tokens.iter().filter(|t| t.color == EnemyColor::Red).count(),
            3,
            "Red draws must proceed unaffected after White/Gray exhaustion"
        );
        assert_eq!(
            army.tokens.iter().filter(|t| t.color == EnemyColor::Green).count(),
            6,
            "Green draws must proceed unaffected after White/Gray exhaustion"
        );
        assert_eq!(army.remaining_count(), 10);
    }

    #[test]
    fn create_volkare_army_does_not_overallocate_on_huge_level_with_empty_piles() {
        let mut rng = RngState::new(1);
        let mut empty_piles = EnemyTokenPiles::default();
        let army = create_volkare_army(u32::MAX, false, &mut empty_piles, &mut rng);
        assert_eq!(army.level, u32::MAX);
        assert!(army.tokens.is_empty());
        assert!(army.is_defeated());
    }

    #[test]
    fn add_volkare_army_token_appends_face_up_and_face_down_and_handles_empty_pile() {
        let mut rng = RngState::new(13);
        let mut piles = create_enemy_token_piles(&mut rng);
        let mut army = create_volkare_army(4, false, &mut piles, &mut rng);
        assert_eq!(army.remaining_count(), 4);
        assert_eq!(army.unrevealed_count(), 4);

        let added_face_up =
            add_volkare_army_token(&mut army, EnemyColor::Gray, true, &mut piles, &mut rng)
                .expect("gray pile has tokens available");
        assert_eq!(army.remaining_count(), 5);
        assert_eq!(army.unrevealed_count(), 4);
        let face_up_token = army.tokens.last().unwrap();
        assert_eq!(face_up_token.token_id, added_face_up);
        assert_eq!(face_up_token.color, EnemyColor::Gray);
        assert!(face_up_token.is_revealed);
        let client_after_face_up = to_client_volkare_army(&army);
        let client_face_up = client_after_face_up.tokens.last().unwrap();
        assert!(client_face_up.is_revealed);
        assert_eq!(client_face_up.token_id, Some(added_face_up));

        let added_face_down =
            add_volkare_army_token(&mut army, EnemyColor::Red, false, &mut piles, &mut rng)
                .expect("red pile has tokens available");
        assert_eq!(army.remaining_count(), 6);
        assert_eq!(army.unrevealed_count(), 5);
        let face_down_token = army.tokens.last().unwrap();
        assert_eq!(face_down_token.token_id, added_face_down);
        assert_eq!(face_down_token.color, EnemyColor::Red);
        assert!(!face_down_token.is_revealed);
        let client_after_face_down = to_client_volkare_army(&army);
        let client_face_down = client_after_face_down.tokens.last().unwrap();
        assert_eq!(client_face_down.color, EnemyColor::Red);
        assert!(!client_face_down.is_revealed);
        assert_eq!(client_face_down.token_id, None);

        // Exhaust Gray draw + discard and verify None without mutating army.
        piles.gray_draw.clear();
        piles.gray_discard.clear();
        assert_eq!(
            add_volkare_army_token(&mut army, EnemyColor::Gray, false, &mut piles, &mut rng),
            None
        );
        assert_eq!(army.remaining_count(), 6);
    }

    #[test]
    fn create_and_recruit_reshuffle_nonempty_discard_when_draw_pile_is_empty() {
        let mut rng = RngState::new(71);
        let mut piles = create_enemy_token_piles(&mut rng);

        // Move all White and Green draw tokens into their discard piles so draw piles are empty.
        let white_pool = std::mem::take(&mut piles.white_draw);
        let green_pool = std::mem::take(&mut piles.green_draw);
        let white_total = white_pool.len();
        let green_total = green_pool.len();
        piles.white_discard = white_pool.clone();
        piles.green_discard = green_pool.clone();

        // Level 5 requires (1 White, 0 Gray, 1 Red, 2 Green).
        let mut army = create_volkare_army(5, false, &mut piles, &mut rng);
        assert_eq!(army.remaining_count(), 4);
        assert!(piles.white_discard.is_empty());
        assert!(piles.green_discard.is_empty());
        assert_eq!(piles.white_draw.len(), white_total - 1);
        assert_eq!(piles.green_draw.len(), green_total - 2);
        let drawn_white: Vec<&EnemyTokenId> = army
            .tokens
            .iter()
            .filter(|t| t.color == EnemyColor::White)
            .map(|t| &t.token_id)
            .collect();
        assert_eq!(drawn_white.len(), 1);
        assert!(white_pool.contains(drawn_white[0]));
        let drawn_green: Vec<&EnemyTokenId> = army
            .tokens
            .iter()
            .filter(|t| t.color == EnemyColor::Green)
            .map(|t| &t.token_id)
            .collect();
        assert_eq!(drawn_green.len(), 2);
        assert!(drawn_green.iter().all(|id| green_pool.contains(*id)));

        // Recruit a face-down Gray token when gray_draw is empty and gray_discard has 2 tokens.
        let gray_discard_pair: Vec<EnemyTokenId> = piles.gray_draw.drain(..2).collect();
        piles.gray_draw.clear();
        piles.gray_discard = gray_discard_pair.clone();

        let recruited =
            add_volkare_army_token(&mut army, EnemyColor::Gray, false, &mut piles, &mut rng)
                .expect("should reshuffle gray discard pile and draw one token");
        assert!(gray_discard_pair.contains(&recruited));
        assert!(piles.gray_discard.is_empty());
        assert_eq!(piles.gray_draw.len(), 1);
        assert_eq!(army.remaining_count(), 5);
        let last = army.tokens.last().unwrap();
        assert_eq!(last.token_id, recruited);
        assert!(!last.is_revealed);
        assert_eq!(to_client_volkare_army(&army).tokens.last().unwrap().token_id, None);
    }

    #[test]
    fn reveal_single_and_all_tokens_track_transitions_and_client_redaction() {
        let mut rng = RngState::new(21);
        let mut piles = create_enemy_token_piles(&mut rng);
        let mut army = create_volkare_army(4, false, &mut piles, &mut rng);

        // Initially all face down -> client view redacts every token_id.
        let hidden_view = to_client_volkare_army(&army);
        assert_eq!(hidden_view.level, 4);
        assert!(!hidden_view.is_defeated);
        assert_eq!(hidden_view.tokens.len(), 4);
        assert!(hidden_view
            .tokens
            .iter()
            .all(|t| !t.is_revealed && t.token_id.is_none()));

        // Out-of-bounds reveal returns false.
        assert!(!reveal_volkare_token(&mut army, 4));
        assert_eq!(army.unrevealed_count(), 4);

        // Revealing index 1 transitions false -> true once.
        assert!(reveal_volkare_token(&mut army, 1));
        assert!(!reveal_volkare_token(&mut army, 1));
        assert_eq!(army.unrevealed_count(), 3);

        let partial_view = to_client_volkare_army(&army);
        assert_eq!(
            partial_view.tokens[1].token_id,
            Some(army.tokens[1].token_id.clone())
        );
        assert!(partial_view.tokens[1].is_revealed);
        assert_eq!(partial_view.tokens[0].token_id, None);
        assert_eq!(partial_view.tokens[2].token_id, None);

        // reveal_all transitions remaining 3 tokens and returns false on second call.
        assert!(reveal_all_volkare_tokens(&mut army));
        assert!(!reveal_all_volkare_tokens(&mut army));
        assert_eq!(army.unrevealed_count(), 0);

        let revealed_view = to_client_volkare_army(&army);
        for (client_tok, real_tok) in revealed_view.tokens.iter().zip(army.tokens.iter()) {
            assert!(client_tok.is_revealed);
            assert_eq!(client_tok.color, real_tok.color);
            assert_eq!(client_tok.token_id, Some(real_tok.token_id.clone()));
        }
    }

    #[test]
    fn eliminate_volkare_tokens_removes_duplicates_one_for_one_and_discards() {
        let mut rng = RngState::new(55);
        let mut piles = create_enemy_token_piles(&mut rng);

        let prowler_1 = EnemyTokenId::from(format_enemy_token_id(ENEMY_PROWLERS, 1));
        let prowler_2 = EnemyTokenId::from(format_enemy_token_id(ENEMY_PROWLERS, 2));
        let missing = EnemyTokenId::from(format_enemy_token_id(ENEMY_PROWLERS, 99));

        let mut army = VolkareArmyState {
            level: 4,
            tokens: vec![
                HexEnemy {
                    token_id: prowler_1.clone(),
                    color: EnemyColor::Green,
                    is_revealed: true,
                },
                HexEnemy {
                    token_id: prowler_2.clone(),
                    color: EnemyColor::Green,
                    is_revealed: false,
                },
            ],
        };

        // Removing prowler_1 (plus an unknown ID) removes only prowler_1 and keeps prowler_2 alive.
        let removed = eliminate_volkare_tokens(
            &mut army,
            &[prowler_1.clone(), missing.clone()],
            &mut piles,
        );
        assert_eq!(removed, vec![(prowler_1.clone(), EnemyColor::Green)]);
        assert_eq!(piles.green_discard, vec![prowler_1.clone()]);
        assert_eq!(army.remaining_count(), 1);
        assert_eq!(army.tokens[0].token_id, prowler_2);
        assert!(!army.is_defeated());

        // Passing duplicate IDs for the single remaining token removes it once.
        let removed_final = eliminate_volkare_tokens(
            &mut army,
            &[prowler_2.clone(), prowler_2.clone()],
            &mut piles,
        );
        assert_eq!(removed_final, vec![(prowler_2.clone(), EnemyColor::Green)]);
        assert_eq!(piles.green_discard, vec![prowler_1, prowler_2]);
        assert!(army.is_defeated());
        assert_eq!(army.remaining_count(), 0);
        assert_eq!(army.unrevealed_count(), 0);

        let defeated_view = to_client_volkare_army(&army);
        assert_eq!(defeated_view.level, 4);
        assert!(defeated_view.tokens.is_empty());
        assert!(defeated_view.is_defeated);
    }

    #[test]
    fn client_state_projects_volkare_army_and_defaults_legacy_volkare_serde() {
        let mut state = create_solo_game(42, Hero::Norowas);
        spawn_volkare(&mut state, None, VolkareMovementMode::Moving);

        // Uninitialized army (`None`) is omitted from serialized state and client projection.
        let volkare_json = serde_json::to_value(state.volkare.as_ref().unwrap()).unwrap();
        assert!(volkare_json.get("army").is_none());
        let client_before = crate::client_state::to_client_state(&state, &state.players[0].id);
        assert!(client_before.volkare.unwrap().army.is_none());

        // Populate a level-4 face-down army on VolkareState.
        let army = create_volkare_army(4, false, &mut state.enemy_tokens, &mut state.rng);
        let token_ids: Vec<EnemyTokenId> = army.tokens.iter().map(|t| t.token_id.clone()).collect();
        state.volkare.as_mut().unwrap().army = Some(army);

        let client_hidden = crate::client_state::to_client_state(&state, &state.players[0].id);
        let client_army = client_hidden.volkare.unwrap().army.unwrap();
        assert_eq!(client_army.level, 4);
        assert!(!client_army.is_defeated);
        assert_eq!(client_army.tokens.len(), 4);
        assert!(client_army
            .tokens
            .iter()
            .all(|t| !t.is_revealed && t.token_id.is_none()));

        // Eliminate every token -> initialized level 4 army still projects with is_defeated = true.
        eliminate_volkare_tokens(
            state.volkare.as_mut().unwrap().army.as_mut().unwrap(),
            &token_ids,
            &mut state.enemy_tokens,
        );
        let client_defeated = crate::client_state::to_client_state(&state, &state.players[0].id);
        let defeated_army = client_defeated.volkare.unwrap().army.unwrap();
        assert_eq!(defeated_army.level, 4);
        assert!(defeated_army.tokens.is_empty());
        assert!(defeated_army.is_defeated);

        // Legacy JSON missing `army` deserializes cleanly as `None` via #[serde(default)].
        let mut json = serde_json::to_value(state.volkare.as_ref().unwrap()).unwrap();
        json.as_object_mut().unwrap().remove("army");
        let restored: VolkareState = serde_json::from_value(json).unwrap();
        assert_eq!(restored.army, None);
    }

    #[test]
    fn respawning_volkare_returns_previous_army_tokens_to_discard_piles() {
        let mut state = create_solo_game(123, Hero::Norowas);
        spawn_volkare(&mut state, None, VolkareMovementMode::Moving);
        let army = create_volkare_army(8, false, &mut state.enemy_tokens, &mut state.rng);
        let original_tokens: Vec<(EnemyTokenId, EnemyColor)> = army
            .tokens
            .iter()
            .map(|t| (t.token_id.clone(), t.color))
            .collect();
        state.volkare.as_mut().unwrap().army = Some(army);

        // Respawning Volkare replaces state.volkare and must return all previously owned tokens.
        spawn_volkare(&mut state, None, VolkareMovementMode::Static);
        assert!(state.volkare.as_ref().unwrap().army.is_none());
        for (token_id, color) in &original_tokens {
            let (_, discard) = state.enemy_tokens.piles_mut(*color);
            assert!(
                discard.contains(token_id),
                "respawn must return {token_id:?} to {color:?} discard pile"
            );
        }
    }
}
