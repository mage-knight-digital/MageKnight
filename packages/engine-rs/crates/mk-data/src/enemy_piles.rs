//! Enemy token pile creation and drawing helpers.
//!
//! Multiple tokens per enemy definition based on `copies` count. Token IDs use the format `"{enemy_id}_{counter}"`.
//! Drawing takes from the top (index 0) of the draw pile. If empty, reshuffles discard.

use mk_types::enums::{EnemyColor, RampagingEnemyType, SiteType};
use mk_types::ids::EnemyTokenId;
use mk_types::rng::RngState;
use mk_types::state::EnemyTokenPiles;

use crate::enemies::{all_enemy_ids_for_color, get_enemy};

/// Sentinel token ID placed face-down on a Mine when both brown draw and discard piles are empty.
/// Replaced with a real brown enemy token when the mine is entered (`EnterSite`).
pub const SUBSTITUTE_BROWN_TOKEN_ID: &str = "substitute_brown";

// =============================================================================
// Pile creation
// =============================================================================

/// Create shuffled enemy token piles for a game.
/// Multiple tokens per enemy definition based on `copies` count, shuffled per color.
pub fn create_enemy_token_piles(rng: &mut RngState) -> EnemyTokenPiles {
    let mut piles = EnemyTokenPiles::default();

    let mut counter = 0u32;

    for &color in &[
        EnemyColor::Green, EnemyColor::Gray, EnemyColor::Brown,
        EnemyColor::Violet, EnemyColor::White, EnemyColor::Red,
    ] {
        let ids = all_enemy_ids_for_color(color);
        let mut tokens: Vec<EnemyTokenId> = Vec::new();
        for &id in ids {
            let copies = get_enemy(id).map(|e| e.copies).unwrap_or(2);
            for _ in 0..copies {
                counter += 1;
                tokens.push(EnemyTokenId::from(format_enemy_token_id(id, counter)));
            }
        }
        rng.shuffle(&mut tokens);

        let draw = get_draw_pile_mut(&mut piles, color);
        *draw = tokens;
    }

    piles
}

// =============================================================================
// Token ID helpers
// =============================================================================

/// Format an enemy token ID from its canonical enemy ID and 1-based copy counter.
///
/// Inverse of [`enemy_id_from_token`]. Example: `(ENEMY_CURSED_HAGS, 3)` → `"cursed_hags_3"`.
pub fn format_enemy_token_id(enemy_id: &str, counter: u32) -> String {
    format!("{enemy_id}_{counter}")
}

/// Extract the enemy definition ID from a token ID.
///
/// Token format: `"{enemy_id}_{counter}"`. Pops the last `_N` segment.
/// Example: `"cursed_hags_3"` → `"cursed_hags"`.
pub fn enemy_id_from_token(token_id: &EnemyTokenId) -> String {
    let s = token_id.as_str();
    match s.rfind('_') {
        Some(pos) => s[..pos].to_string(),
        None => s.to_string(),
    }
}

// =============================================================================
// Drawing
// =============================================================================

/// Draw a token from a color's draw pile.
///
/// If the draw pile is empty, reshuffles the discard pile into draw.
/// Returns `None` if both piles are empty.
pub fn draw_enemy_token(
    piles: &mut EnemyTokenPiles,
    color: EnemyColor,
    rng: &mut RngState,
) -> Option<EnemyTokenId> {
    let draw = get_draw_pile_mut(piles, color);

    if !draw.is_empty() {
        return Some(draw.remove(0));
    }

    // Reshuffle discard into draw
    let discard = get_discard_pile_mut(piles, color);
    if discard.is_empty() {
        return None;
    }

    let mut reshuffled: Vec<EnemyTokenId> = std::mem::take(discard);
    rng.shuffle(&mut reshuffled);

    let draw = get_draw_pile_mut(piles, color);
    *draw = reshuffled;

    if draw.is_empty() {
        None
    } else {
        Some(draw.remove(0))
    }
}

// =============================================================================
// Site/Rampaging mapping
// =============================================================================

/// Defender configuration: color and count of enemies placed at a site.
pub struct SiteDefenderConfig {
    pub color: EnemyColor,
    pub count: u32,
}

/// Get the pile color for a rampaging enemy type.
pub fn rampaging_enemy_color(rampaging_type: RampagingEnemyType) -> EnemyColor {
    match rampaging_type {
        RampagingEnemyType::OrcMarauder => EnemyColor::Green,
        RampagingEnemyType::Draconum => EnemyColor::Red,
    }
}

/// Reputation bonus for defeating a rampaging enemy encounter.
///
/// Marauding Orcs: +1 reputation per token defeated.
/// Draconum: +2 reputation per token defeated.
pub fn rampaging_reputation_bonus(rampaging_type: RampagingEnemyType) -> i32 {
    match rampaging_type {
        RampagingEnemyType::OrcMarauder => 1,
        RampagingEnemyType::Draconum => 2,
    }
}

/// Site type → defender config at tile reveal time, or None for safe/deferred sites.
///
/// NOTE: Dungeon/Tomb/MonsterDen/SpawningGrounds enemies are drawn when the player
/// enters the site, not at tile reveal. AncientRuins use ruins tokens.
pub fn site_defender_config(site_type: SiteType) -> Option<SiteDefenderConfig> {
    match site_type {
        SiteType::Keep => Some(SiteDefenderConfig { color: EnemyColor::Gray, count: 1 }),
        SiteType::MageTower => Some(SiteDefenderConfig { color: EnemyColor::Violet, count: 1 }),
        SiteType::Maze | SiteType::Labyrinth => Some(SiteDefenderConfig { color: EnemyColor::Brown, count: 1 }),
        // Safe sites, deferred sites, cities
        _ => None,
    }
}

/// Whether site enemies are face-up (revealed) when placed.
pub fn is_site_enemy_revealed(site_type: SiteType) -> bool {
    match site_type {
        // Fortified sites — face DOWN
        SiteType::Keep | SiteType::MageTower | SiteType::City => false,
        // Everything else — face UP
        _ => true,
    }
}

/// Get read-only access to a color's draw pile.
pub fn get_draw_pile(piles: &EnemyTokenPiles, color: EnemyColor) -> &[EnemyTokenId] {
    match color {
        EnemyColor::Green => &piles.green_draw,
        EnemyColor::Gray => &piles.gray_draw,
        EnemyColor::Brown => &piles.brown_draw,
        EnemyColor::Violet => &piles.violet_draw,
        EnemyColor::White => &piles.white_draw,
        EnemyColor::Red => &piles.red_draw,
    }
}

/// Discard an enemy token to its color's discard pile.
pub fn discard_enemy_token(piles: &mut EnemyTokenPiles, token_id: &EnemyTokenId, color: EnemyColor) {
    get_discard_pile_mut(piles, color).push(token_id.clone());
}

// =============================================================================
// Internal helpers
// =============================================================================

fn get_draw_pile_mut(piles: &mut EnemyTokenPiles, color: EnemyColor) -> &mut Vec<EnemyTokenId> {
    match color {
        EnemyColor::Green => &mut piles.green_draw,
        EnemyColor::Gray => &mut piles.gray_draw,
        EnemyColor::Brown => &mut piles.brown_draw,
        EnemyColor::Violet => &mut piles.violet_draw,
        EnemyColor::White => &mut piles.white_draw,
        EnemyColor::Red => &mut piles.red_draw,
    }
}

fn get_discard_pile_mut(piles: &mut EnemyTokenPiles, color: EnemyColor) -> &mut Vec<EnemyTokenId> {
    match color {
        EnemyColor::Green => &mut piles.green_discard,
        EnemyColor::Gray => &mut piles.gray_discard,
        EnemyColor::Brown => &mut piles.brown_discard,
        EnemyColor::Violet => &mut piles.violet_discard,
        EnemyColor::White => &mut piles.white_discard,
        EnemyColor::Red => &mut piles.red_discard,
    }
}

// =============================================================================
// Tests
// =============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn create_piles_has_correct_sizes() {
        let mut rng = RngState::new(42);
        let piles = create_enemy_token_piles(&mut rng);
        assert_eq!(piles.green_draw.len(), 40);
        assert_eq!(piles.gray_draw.len(), 15);
        assert_eq!(piles.brown_draw.len(), 32);
        assert_eq!(piles.violet_draw.len(), 14);
        assert_eq!(piles.white_draw.len(), 20);
        assert_eq!(piles.red_draw.len(), 22);
    }

    #[test]
    fn create_piles_discard_empty() {
        let mut rng = RngState::new(42);
        let piles = create_enemy_token_piles(&mut rng);
        assert!(piles.green_discard.is_empty());
        assert!(piles.gray_discard.is_empty());
        assert!(piles.brown_discard.is_empty());
        assert!(piles.violet_discard.is_empty());
        assert!(piles.white_discard.is_empty());
        assert!(piles.red_discard.is_empty());
    }

    #[test]
    fn enemy_id_from_token_simple() {
        use crate::enemies::ENEMY_PROWLERS;
        let token = EnemyTokenId::from(format_enemy_token_id(ENEMY_PROWLERS, 1));
        assert_eq!(token.as_str(), "prowlers_1");
        assert_eq!(enemy_id_from_token(&token), ENEMY_PROWLERS);
    }

    #[test]
    fn enemy_id_from_token_underscored() {
        use crate::enemies::ENEMY_CURSED_HAGS;
        let token = EnemyTokenId::from(format_enemy_token_id(ENEMY_CURSED_HAGS, 3));
        assert_eq!(token.as_str(), "cursed_hags_3");
        assert_eq!(enemy_id_from_token(&token), ENEMY_CURSED_HAGS);
    }

    #[test]
    fn enemy_id_from_token_deep_underscored() {
        use crate::enemies::ENEMY_ORC_WAR_BEASTS;
        let token = EnemyTokenId::from(format_enemy_token_id(ENEMY_ORC_WAR_BEASTS, 7));
        assert_eq!(token.as_str(), "orc_war_beasts_7");
        assert_eq!(enemy_id_from_token(&token), ENEMY_ORC_WAR_BEASTS);
    }

    #[test]
    fn draw_enemy_token_basic() {
        let mut rng = RngState::new(42);
        let mut piles = create_enemy_token_piles(&mut rng);
        let token = draw_enemy_token(&mut piles, EnemyColor::Green, &mut rng);
        assert!(token.is_some());
        assert_eq!(piles.green_draw.len(), 39);
    }

    #[test]
    fn draw_enemy_token_exhausts_pile() {
        let mut rng = RngState::new(42);
        let mut piles = create_enemy_token_piles(&mut rng);
        // Draw all green tokens
        for _ in 0..40 {
            let token = draw_enemy_token(&mut piles, EnemyColor::Green, &mut rng);
            assert!(token.is_some());
        }
        // Next draw should return None (empty draw + empty discard)
        let token = draw_enemy_token(&mut piles, EnemyColor::Green, &mut rng);
        assert!(token.is_none());
    }

    #[test]
    fn draw_enemy_token_reshuffles_discard() {
        let mut rng = RngState::new(42);
        let mut piles = create_enemy_token_piles(&mut rng);
        // Draw one token
        let token = draw_enemy_token(&mut piles, EnemyColor::Green, &mut rng).unwrap();
        // Put it in discard
        piles.green_discard.push(token.clone());
        // Draw all remaining
        for _ in 0..39 {
            draw_enemy_token(&mut piles, EnemyColor::Green, &mut rng).unwrap();
        }
        // Draw pile now empty, discard has 1 token
        assert!(piles.green_draw.is_empty());
        assert_eq!(piles.green_discard.len(), 1);
        // Next draw should reshuffle and return the discarded token
        let reshuffled = draw_enemy_token(&mut piles, EnemyColor::Green, &mut rng);
        assert!(reshuffled.is_some());
        assert_eq!(reshuffled.unwrap(), token);
    }

    #[test]
    fn rampaging_enemy_color_mapping() {
        assert_eq!(rampaging_enemy_color(RampagingEnemyType::OrcMarauder), EnemyColor::Green);
        assert_eq!(rampaging_enemy_color(RampagingEnemyType::Draconum), EnemyColor::Red);
    }

    #[test]
    fn rampaging_reputation_bonus_values() {
        assert_eq!(rampaging_reputation_bonus(RampagingEnemyType::OrcMarauder), 1);
        assert_eq!(rampaging_reputation_bonus(RampagingEnemyType::Draconum), 2);
    }

    #[test]
    fn site_defender_config_keep() {
        let config = site_defender_config(SiteType::Keep).unwrap();
        assert_eq!(config.color, EnemyColor::Gray);
        assert_eq!(config.count, 1);
    }

    #[test]
    fn site_defender_config_mage_tower() {
        let config = site_defender_config(SiteType::MageTower).unwrap();
        assert_eq!(config.color, EnemyColor::Violet);
        assert_eq!(config.count, 1);
    }

    #[test]
    fn site_defender_config_village_none() {
        assert!(site_defender_config(SiteType::Village).is_none());
    }

    #[test]
    fn site_defender_config_dungeon_none() {
        assert!(site_defender_config(SiteType::Dungeon).is_none());
    }

    #[test]
    fn site_enemy_revealed_keep() {
        assert!(!is_site_enemy_revealed(SiteType::Keep));
    }

    #[test]
    fn site_enemy_revealed_monster_den() {
        assert!(is_site_enemy_revealed(SiteType::MonsterDen));
    }
}
