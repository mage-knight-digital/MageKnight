//! Enemy token pile creation and drawing helpers.
//!
//! Multiple tokens per enemy definition based on `copies` count. Token IDs use the format `"{enemy_id}_{counter}"`.
//! Drawing takes from the top (index 0) of the draw pile. If empty, reshuffles discard.

use mk_types::enums::{EnemyColor, Faction, ManaColor, RampagingEnemyType, SiteType, ALL_FACTIONS};
use mk_types::ids::EnemyTokenId;
use mk_types::rng::RngState;
use mk_types::state::{EnemyTokenPiles, FactionEnemyPiles};

use crate::enemies::{all_enemy_ids_for_color, enemy_ids_for_color_and_faction, get_enemy};
use crate::pile_helpers::{create_shuffled_pile, TokenPileStore};

/// Helper returning mutable `(draw, discard)` references for a faction color inside `FactionEnemyPiles`.
fn faction_color_piles_mut(
    piles: &mut FactionEnemyPiles,
    color: EnemyColor,
) -> Option<(&mut Vec<EnemyTokenId>, &mut Vec<EnemyTokenId>)> {
    match color {
        EnemyColor::Green => Some((&mut piles.green_draw, &mut piles.green_discard)),
        EnemyColor::Brown => Some((&mut piles.brown_draw, &mut piles.brown_discard)),
        EnemyColor::Red => Some((&mut piles.red_draw, &mut piles.red_discard)),
        EnemyColor::Gray | EnemyColor::Violet | EnemyColor::White => None,
    }
}

/// Returns the faction of an enemy token by looking up its enemy definition.
fn token_faction(token_id: &EnemyTokenId) -> Option<Faction> {
    get_enemy(&enemy_id_from_token(token_id)).and_then(|d| d.faction)
}

impl TokenPileStore<EnemyColor, EnemyTokenId> for EnemyTokenPiles {
    fn piles_mut(&mut self, color: EnemyColor) -> (&mut Vec<EnemyTokenId>, &mut Vec<EnemyTokenId>) {
        match color {
            EnemyColor::Green => (&mut self.green_draw, &mut self.green_discard),
            EnemyColor::Gray => (&mut self.gray_draw, &mut self.gray_discard),
            EnemyColor::Brown => (&mut self.brown_draw, &mut self.brown_discard),
            EnemyColor::Violet => (&mut self.violet_draw, &mut self.violet_discard),
            EnemyColor::White => (&mut self.white_draw, &mut self.white_discard),
            EnemyColor::Red => (&mut self.red_draw, &mut self.red_discard),
        }
    }

    fn discard_token(&mut self, color: EnemyColor, token: &EnemyTokenId) {
        if self.is_faction_sorted() {
            if let Some(faction) = token_faction(token) {
                if let Some(fp) = self.faction_piles.get_mut(&faction) {
                    if let Some((_, discard)) = faction_color_piles_mut(fp, color) {
                        discard.push(token.clone());
                        return;
                    }
                }
            }
        }
        let (_, discard) = self.piles_mut(color);
        discard.push(token.clone());
    }
}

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
        let tokens = create_shuffled_pile(
            ids.iter().map(|&id| (id, get_enemy(id).map(|e| e.copies).unwrap_or(2))),
            |id| {
                counter += 1;
                EnemyTokenId::from(format_enemy_token_id(id, counter))
            },
            rng,
        );

        let (draw, _) = piles.piles_mut(color);
        *draw = tokens;
    }

    piles
}

/// Create shuffled enemy token piles, optionally separating Shades of Tezla faction
/// enemies into `EnemyTokenPiles::faction_piles`.
///
/// When `sort_by_faction` is `false`, delegates directly to [`create_enemy_token_piles`]
/// (preserving identical mixed-pile contents and RNG sequence).
/// When `sort_by_faction` is `true`, standard color piles hold only non-faction tokens
/// (`20/15/18/14/20/12`), `faction_piles` holds per-faction Green/Brown/Red piles
/// (Elementalist: `10/8/6`, Dark Crusaders: `10/6/4`), and token copy counters remain
/// globally unique (`1..=143`).
pub fn create_enemy_token_piles_with_options(
    rng: &mut RngState,
    sort_by_faction: bool,
) -> EnemyTokenPiles {
    if !sort_by_faction {
        return create_enemy_token_piles(rng);
    }

    let mut piles = EnemyTokenPiles::default();
    let mut counter = 0u32;

    for &color in &[
        EnemyColor::Green,
        EnemyColor::Gray,
        EnemyColor::Brown,
        EnemyColor::Violet,
        EnemyColor::White,
        EnemyColor::Red,
    ] {
        let ids = enemy_ids_for_color_and_faction(color, None);
        let tokens = create_shuffled_pile(
            ids.iter()
                .map(|&id| (id, get_enemy(id).map(|e| e.copies).unwrap_or(2))),
            |id| {
                counter += 1;
                EnemyTokenId::from(format_enemy_token_id(id, counter))
            },
            rng,
        );
        let (draw, _) = piles.piles_mut(color);
        *draw = tokens;
    }

    for &faction in &ALL_FACTIONS {
        let mut faction_piles = FactionEnemyPiles::default();
        for &color in &[EnemyColor::Green, EnemyColor::Brown, EnemyColor::Red] {
            let ids = enemy_ids_for_color_and_faction(color, Some(faction));
            let tokens = create_shuffled_pile(
                ids.iter()
                    .map(|&id| (id, get_enemy(id).map(|e| e.copies).unwrap_or(2))),
                |id| {
                    counter += 1;
                    EnemyTokenId::from(format_enemy_token_id(id, counter))
                },
                rng,
            );
            if let Some((draw, _)) = faction_color_piles_mut(&mut faction_piles, color) {
                *draw = tokens;
            }
        }
        piles.faction_piles.insert(faction, faction_piles);
    }

    piles
}

/// Result of rolling a mana die to pick a Shades of Tezla faction and draw an enemy token.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RandomFactionDraw {
    pub die_color: ManaColor,
    pub faction: Faction,
    pub token_id: Option<EnemyTokenId>,
}

/// Draw an enemy token of `color` belonging to `faction`.
///
/// Only `Green`, `Brown`, and `Red` have faction enemies; returns `None` for other colors.
///
/// - In faction-sorted mode (`piles.is_faction_sorted()`), draws from
///   `piles.faction_piles[&faction]` for `color`, reshuffling that faction+color discard
///   into its draw pile if empty.
/// - In mixed mode (`piles.faction_piles.is_empty()`), removes the first matching-faction
///   token from the standard `color` draw pile. If none is in `draw`, extracts all matching
///   tokens from `discard` (even when non-matching tokens remain in `draw`), shuffles them
///   with `rng`, removes and returns index 0, and appends any remaining matching tokens to `draw`.
pub fn draw_enemy_token_for_faction(
    piles: &mut EnemyTokenPiles,
    color: EnemyColor,
    faction: Faction,
    rng: &mut RngState,
) -> Option<EnemyTokenId> {
    if !matches!(color, EnemyColor::Green | EnemyColor::Brown | EnemyColor::Red) {
        return None;
    }

    if piles.is_faction_sorted() {
        let fp = piles.faction_piles.get_mut(&faction)?;
        let (draw, discard) = faction_color_piles_mut(fp, color)?;
        if draw.is_empty() {
            if discard.is_empty() {
                return None;
            }
            let mut reshuffled = std::mem::take(discard);
            rng.shuffle(&mut reshuffled);
            *draw = reshuffled;
        }
        return Some(draw.remove(0));
    }

    draw_from_mixed_pile(piles, color, Some(faction), rng)
}

fn draw_from_mixed_pile(
    piles: &mut EnemyTokenPiles,
    color: EnemyColor,
    faction: Option<Faction>,
    rng: &mut RngState,
) -> Option<EnemyTokenId> {
    let matches = |token: &EnemyTokenId| {
        get_enemy(&enemy_id_from_token(token)).is_some_and(|def| def.faction == faction)
    };
    let (draw, discard) = piles.piles_mut(color);
    if let Some(pos) = draw.iter().position(matches) {
        return Some(draw.remove(pos));
    }

    let mut matching_discard: Vec<_> = discard.extract_if(.., |token| matches(token)).collect();
    if matching_discard.is_empty() {
        return None;
    }

    rng.shuffle(&mut matching_discard);
    let drawn = matching_discard.remove(0);
    draw.extend(matching_discard);
    Some(drawn)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FactionEnemyDraw {
    pub token_id: EnemyTokenId,
    /// Scenario allegiance, including for substitute enemies.
    pub faction: Faction,
    /// A regular substitute has no printed faction and earns no faction token.
    pub printed_faction: Option<Faction>,
}

/// Draw one accompanying enemy, exhausting matching discards before substituting
/// a regular enemy of the same color. The opposing faction is never eligible.
pub fn draw_faction_enemy_or_substitute(
    piles: &mut EnemyTokenPiles,
    color: EnemyColor,
    faction: Faction,
    rng: &mut RngState,
) -> Option<FactionEnemyDraw> {
    if !matches!(color, EnemyColor::Green | EnemyColor::Brown | EnemyColor::Red) {
        return None;
    }
    if let Some(token_id) = draw_enemy_token_for_faction(piles, color, faction, rng) {
        return Some(FactionEnemyDraw {
            token_id,
            faction,
            printed_faction: Some(faction),
        });
    }

    let token_id = if piles.is_faction_sorted() {
        piles.draw_token(color, rng)
    } else {
        draw_from_mixed_pile(piles, color, None, rng)
    }?;
    Some(FactionEnemyDraw {
        token_id,
        faction,
        printed_faction: None,
    })
}

/// Roll a mana die to select a Shades of Tezla faction and draw an enemy token of `color`.
pub fn draw_random_faction_enemy(
    piles: &mut EnemyTokenPiles,
    color: EnemyColor,
    rng: &mut RngState,
) -> RandomFactionDraw {
    let die_color = ManaColor::roll(rng);
    let faction = Faction::from_mana_die(die_color);
    let token_id = draw_enemy_token_for_faction(piles, color, faction, rng);
    RandomFactionDraw {
        die_color,
        faction,
        token_id,
    }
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
/// NOTE: Dungeon/Tomb/MonsterDen/SpawningGrounds/Maze/Labyrinth enemies are drawn
/// when the player enters the site, not at tile reveal. AncientRuins use ruins tokens.
pub fn site_defender_config(site_type: SiteType) -> Option<SiteDefenderConfig> {
    match site_type {
        SiteType::Keep => Some(SiteDefenderConfig { color: EnemyColor::Gray, count: 1 }),
        SiteType::MageTower => Some(SiteDefenderConfig { color: EnemyColor::Violet, count: 1 }),
        // Safe sites, deferred sites (including Maze/Labyrinth), cities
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
    fn enemy_pile_draw_basic() {
        let mut rng = RngState::new(42);
        let mut piles = create_enemy_token_piles(&mut rng);
        let token = piles.draw_token(EnemyColor::Green, &mut rng);
        assert!(token.is_some());
        assert_eq!(piles.green_draw.len(), 39);
    }

    #[test]
    fn enemy_pile_draw_exhausts_pile() {
        let mut rng = RngState::new(42);
        let mut piles = create_enemy_token_piles(&mut rng);
        // Draw all green tokens
        for _ in 0..40 {
            let token = piles.draw_token(EnemyColor::Green, &mut rng);
            assert!(token.is_some());
        }
        // Next draw should return None (empty draw + empty discard)
        let token = piles.draw_token(EnemyColor::Green, &mut rng);
        assert!(token.is_none());
    }

    #[test]
    fn enemy_pile_draw_reshuffles_discard() {
        let mut rng = RngState::new(42);
        let mut piles = create_enemy_token_piles(&mut rng);
        // Draw one token
        let token = piles.draw_token(EnemyColor::Green, &mut rng).unwrap();
        // Put it in discard
        piles.discard_token(EnemyColor::Green, &token);
        // Draw all remaining
        for _ in 0..39 {
            piles.draw_token(EnemyColor::Green, &mut rng).unwrap();
        }
        // Draw pile now empty, discard has 1 token
        assert!(piles.green_draw.is_empty());
        assert_eq!(piles.green_discard.len(), 1);
        // Next draw should reshuffle and return the discarded token
        let reshuffled = piles.draw_token(EnemyColor::Green, &mut rng);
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
        assert!(site_defender_config(SiteType::Maze).is_none());
        assert!(site_defender_config(SiteType::Labyrinth).is_none());
    }

    #[test]
    fn site_enemy_revealed_keep() {
        assert!(!is_site_enemy_revealed(SiteType::Keep));
    }

    #[test]
    fn site_enemy_revealed_monster_den() {
        assert!(is_site_enemy_revealed(SiteType::MonsterDen));
    }

    #[test]
    fn create_piles_with_options_false_matches_mixed_mode() {
        let mut rng_a = RngState::new(77);
        let mut rng_b = RngState::new(77);
        let mixed = create_enemy_token_piles(&mut rng_a);
        let opts_false = create_enemy_token_piles_with_options(&mut rng_b, false);
        assert_eq!(mixed, opts_false);
        assert!(!opts_false.is_faction_sorted());
        assert_eq!(rng_a.counter, rng_b.counter);
    }

    #[test]
    fn create_piles_faction_sorted_counts_isolation_and_unique_counters() {
        let mut rng = RngState::new(42);
        let mut piles = create_enemy_token_piles_with_options(&mut rng, true);
        assert!(piles.is_faction_sorted());

        // Main piles contain only non-faction tokens.
        assert_eq!(piles.green_draw.len(), 20);
        assert_eq!(piles.gray_draw.len(), 15);
        assert_eq!(piles.brown_draw.len(), 18);
        assert_eq!(piles.violet_draw.len(), 14);
        assert_eq!(piles.white_draw.len(), 20);
        assert_eq!(piles.red_draw.len(), 12);

        for token in piles
            .green_draw
            .iter()
            .chain(&piles.gray_draw)
            .chain(&piles.brown_draw)
            .chain(&piles.violet_draw)
            .chain(&piles.white_draw)
            .chain(&piles.red_draw)
        {
            assert_eq!(
                token_faction(token),
                None,
                "main pile token {token:?} must be non-faction"
            );
        }

        let elem = piles.faction_piles.get(&Faction::Elementalist).unwrap();
        assert_eq!(elem.green_draw.len(), 10);
        assert_eq!(elem.brown_draw.len(), 8);
        assert_eq!(elem.red_draw.len(), 6);
        for token in elem.green_draw.iter().chain(&elem.brown_draw).chain(&elem.red_draw) {
            assert_eq!(token_faction(token), Some(Faction::Elementalist));
        }

        let dc = piles.faction_piles.get(&Faction::DarkCrusaders).unwrap();
        assert_eq!(dc.green_draw.len(), 10);
        assert_eq!(dc.brown_draw.len(), 6);
        assert_eq!(dc.red_draw.len(), 4);
        for token in dc.green_draw.iter().chain(&dc.brown_draw).chain(&dc.red_draw) {
            assert_eq!(token_faction(token), Some(Faction::DarkCrusaders));
        }

        // Token copy counters remain globally unique across 1..=143.
        let mut counters: Vec<u32> = piles
            .green_draw
            .iter()
            .chain(&piles.gray_draw)
            .chain(&piles.brown_draw)
            .chain(&piles.violet_draw)
            .chain(&piles.white_draw)
            .chain(&piles.red_draw)
            .chain(&elem.green_draw)
            .chain(&elem.brown_draw)
            .chain(&elem.red_draw)
            .chain(&dc.green_draw)
            .chain(&dc.brown_draw)
            .chain(&dc.red_draw)
            .map(|t| t.as_str().rsplit('_').next().unwrap().parse::<u32>().unwrap())
            .collect();
        counters.sort_unstable();
        let expected: Vec<u32> = (1..=143).collect();
        assert_eq!(counters, expected);

        piles.clear();
        assert!(!piles.is_faction_sorted());
        assert!(piles.green_draw.is_empty());
        assert!(piles.faction_piles.is_empty());
    }

    #[test]
    fn draw_enemy_token_for_faction_rejects_non_faction_colors() {
        let mut rng = RngState::new(11);
        let mut sorted = create_enemy_token_piles_with_options(&mut rng, true);
        let mut mixed = create_enemy_token_piles(&mut rng);
        for color in [EnemyColor::Gray, EnemyColor::Violet, EnemyColor::White] {
            for faction in ALL_FACTIONS {
                assert!(draw_enemy_token_for_faction(&mut sorted, color, faction, &mut rng).is_none());
                assert!(draw_enemy_token_for_faction(&mut mixed, color, faction, &mut rng).is_none());
                for piles in [&mut sorted, &mut mixed] {
                    assert!(
                        draw_faction_enemy_or_substitute(piles, color, faction, &mut rng).is_none()
                    );
                }
            }
        }
    }

    #[test]
    fn accompanying_enemies_use_matching_draw_then_discard_then_regular_supply() {
        use std::collections::BTreeSet;

        let color = EnemyColor::Red;
        let faction = Faction::DarkCrusaders;
        for sorted in [false, true] {
            let mut rng = RngState::new(27);
            let mut piles = create_enemy_token_piles_with_options(&mut rng, sorted);
            let initial_rng = rng;
            let mut printed = BTreeSet::new();
            for _ in 0..4 {
                let draw = draw_faction_enemy_or_substitute(&mut piles, color, faction, &mut rng)
                    .expect("four Dark Crusader red enemies");
                assert_eq!(draw.faction, faction);
                assert_eq!(draw.printed_faction, Some(faction));
                assert_eq!(token_faction(&draw.token_id), Some(faction));
                assert!(printed.insert(draw.token_id));
            }
            assert_eq!(rng, initial_rng);

            for token in &printed {
                piles.discard_token(color, token);
            }
            for _ in 0..4 {
                let draw = draw_faction_enemy_or_substitute(&mut piles, color, faction, &mut rng)
                    .expect("matching discard precedes regular supply");
                assert_eq!(draw.printed_faction, Some(faction));
                assert!(printed.remove(&draw.token_id));
            }
            assert_eq!(rng.counter, initial_rng.counter + 3);

            let mut regular = BTreeSet::new();
            for _ in 0..12 {
                let draw = draw_faction_enemy_or_substitute(&mut piles, color, faction, &mut rng)
                    .expect("twelve regular red enemies");
                assert_eq!(draw.faction, faction);
                assert_eq!(draw.printed_faction, None);
                let def = get_enemy(&enemy_id_from_token(&draw.token_id)).unwrap();
                assert_eq!((def.color, def.faction), (color, None));
                assert!(regular.insert(draw.token_id));
            }

            let before = piles.clone();
            assert_eq!(
                draw_faction_enemy_or_substitute(&mut piles, color, faction, &mut rng),
                None
            );
            assert_eq!(piles, before);
            assert_eq!(rng.counter, initial_rng.counter + 3);
            let substitute = regular.first().unwrap();
            piles.discard_token(color, substitute);
            assert_eq!(piles.red_discard, std::slice::from_ref(substitute));
            let recycled = draw_faction_enemy_or_substitute(&mut piles, color, faction, &mut rng)
                .expect("regular discard remains eligible");
            assert_eq!(&recycled.token_id, substitute);
            assert_eq!(recycled.printed_faction, None);
        }
    }

    #[test]
    fn draw_enemy_token_for_faction_sorted_mode_reshuffles_and_discards_isolated() {
        let mut rng = RngState::new(99);
        let mut piles = create_enemy_token_piles_with_options(&mut rng, true);

        let mut drawn_dc = Vec::new();
        for _ in 0..4 {
            let t = draw_enemy_token_for_faction(
                &mut piles,
                EnemyColor::Red,
                Faction::DarkCrusaders,
                &mut rng,
            )
            .unwrap();
            assert_eq!(token_faction(&t), Some(Faction::DarkCrusaders));
            drawn_dc.push(t);
        }
        // Exhausted in both draw and discard -> None.
        assert!(
            draw_enemy_token_for_faction(
                &mut piles,
                EnemyColor::Red,
                Faction::DarkCrusaders,
                &mut rng,
            )
            .is_none()
        );
        // Elementalist and non-faction red piles unaffected.
        assert_eq!(piles.red_draw.len(), 12);
        assert_eq!(
            piles.faction_piles.get(&Faction::Elementalist).unwrap().red_draw.len(),
            6
        );

        // Discard via TokenPileStore::discard_token routes back to DarkCrusaders red_discard.
        for t in &drawn_dc {
            piles.discard_token(EnemyColor::Red, t);
        }
        assert!(piles.red_discard.is_empty());
        assert_eq!(
            piles.faction_piles.get(&Faction::DarkCrusaders).unwrap().red_discard.len(),
            4
        );

        // Next draw reshuffles DarkCrusaders red_discard into red_draw.
        let redrawn = draw_enemy_token_for_faction(
            &mut piles,
            EnemyColor::Red,
            Faction::DarkCrusaders,
            &mut rng,
        )
        .unwrap();
        assert!(drawn_dc.contains(&redrawn));
        assert_eq!(
            piles.faction_piles.get(&Faction::DarkCrusaders).unwrap().red_draw.len(),
            3
        );
        assert!(
            piles.faction_piles.get(&Faction::DarkCrusaders).unwrap().red_discard.is_empty()
        );
    }

    #[test]
    fn draw_enemy_token_for_faction_mixed_mode_reshuffles_discard_while_non_matching_remain_in_draw() {
        use crate::enemies::{ENEMY_CENTAUR_OUTRIDERS, ENEMY_PROWLERS, ENEMY_SKELETAL_WARRIORS};

        let mut rng = RngState::new(7);
        let mut piles = EnemyTokenPiles::default();
        let prowlers = EnemyTokenId::from(format_enemy_token_id(ENEMY_PROWLERS, 1));
        let elem = EnemyTokenId::from(format_enemy_token_id(ENEMY_CENTAUR_OUTRIDERS, 2));
        let dc_1 = EnemyTokenId::from(format_enemy_token_id(ENEMY_SKELETAL_WARRIORS, 3));
        let dc_2 = EnemyTokenId::from(format_enemy_token_id(ENEMY_SKELETAL_WARRIORS, 4));

        // Non-matching tokens remain in green_draw while DarkCrusaders tokens are only in discard.
        piles.green_draw = vec![prowlers.clone(), elem.clone()];
        piles.green_discard = vec![prowlers.clone(), dc_1.clone(), dc_2.clone()];

        let drawn = draw_enemy_token_for_faction(
            &mut piles,
            EnemyColor::Green,
            Faction::DarkCrusaders,
            &mut rng,
        )
        .expect("should reshuffle matching DarkCrusaders tokens from discard even when draw is non-empty");
        assert!(drawn == dc_1 || drawn == dc_2);
        // Non-matching discard token stays in discard.
        assert_eq!(piles.green_discard, vec![prowlers.clone()]);
        // Existing draw tokens stay intact, plus the remaining reshuffled DC token.
        assert_eq!(piles.green_draw.len(), 3);
        assert!(piles.green_draw.contains(&prowlers));
        assert!(piles.green_draw.contains(&elem));
        let other_dc = if drawn == dc_1 { &dc_2 } else { &dc_1 };
        assert!(piles.green_draw.contains(other_dc));
    }

    #[test]
    fn draw_random_faction_enemy_matches_die_roll_table() {
        let mut rng_actual = RngState::new(2025);
        let mut rng_expected = RngState::new(2025);
        let mut piles = create_enemy_token_piles_with_options(&mut rng_actual, true);
        let _ = create_enemy_token_piles_with_options(&mut rng_expected, true);

        let expected_die = ManaColor::roll(&mut rng_expected);
        let expected_faction = Faction::from_mana_die(expected_die);

        let result = draw_random_faction_enemy(&mut piles, EnemyColor::Green, &mut rng_actual);
        assert_eq!(result.die_color, expected_die);
        assert_eq!(result.faction, expected_faction);
        let token = result.token_id.expect("should draw a faction green token");
        assert_eq!(token_faction(&token), Some(expected_faction));
    }
}
