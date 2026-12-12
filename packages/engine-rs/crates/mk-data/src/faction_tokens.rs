//! Static Shades of Tezla Faction Token definitions and pile helpers.
//!
//! 12 unique tokens (6 Elementalist + 6 Dark Crusaders), 2 copies each = 24 total.
//! Token IDs are snake_case wire strings matching `#526` / `#527` and Reference Card 377/377.

use mk_types::enums::Faction;
use mk_types::ids::FactionTokenId;
use mk_types::rng::RngState;
use mk_types::state::FactionTokenPiles;

use crate::pile_helpers::{create_shuffled_pile, TokenPileStore};

impl TokenPileStore<Faction, FactionTokenId> for FactionTokenPiles {
    fn piles_mut(
        &mut self,
        faction: Faction,
    ) -> (&mut Vec<FactionTokenId>, &mut Vec<FactionTokenId>) {
        match faction {
            Faction::Elementalist => (&mut self.elementalist_draw, &mut self.elementalist_discard),
            Faction::DarkCrusaders => (
                &mut self.dark_crusaders_draw,
                &mut self.dark_crusaders_discard,
            ),
        }
    }
}

// =============================================================================
// Token ID Constants (No Magic Strings)
// =============================================================================

pub const AMULET_OF_REAWAKENING: &str = "amulet_of_reawakening";
pub const CLOAK_OF_SHIELDING: &str = "cloak_of_shielding";
pub const FIRE_GEM: &str = "fire_gem";
pub const GHOSTLY_ELIXIR: &str = "ghostly_elixir";
pub const HEALING_HERBS: &str = "healing_herbs";
pub const ICE_SHARD: &str = "ice_shard";
pub const MYSTICAL_MAP: &str = "mystical_map";
pub const ORB_OF_TWILIGHT: &str = "orb_of_twilight";
pub const STAFF_OF_CONCEALMENT: &str = "staff_of_concealment";
pub const TOME_OF_RELEARNING: &str = "tome_of_relearning";
pub const VAMPIRIC_CHALICE: &str = "vampiric_chalice";
pub const VIAL_OF_TOXIN: &str = "vial_of_toxin";

/// Fame granted when discarding a faction token while interacting.
pub const FACTION_TOKEN_INTERACTION_FAME: u32 = 1;

/// Influence granted when discarding a faction token while interacting.
pub const FACTION_TOKEN_INTERACTION_INFLUENCE: u32 = 3;

// =============================================================================
// Token Definition Types
// =============================================================================

/// Phase restriction for activating a faction token ability.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FactionTokenPhaseRestriction {
    None,
    NoCombat,
    CombatOnly,
}

/// Static definition of a Shades of Tezla faction token.
#[derive(Debug, Clone, Copy)]
pub struct FactionTokenDef {
    pub id: &'static str,
    pub faction: Faction,
    pub copies: u32,
    pub phase_restriction: FactionTokenPhaseRestriction,
    /// Whether this token's ability is implemented (`false` skips `UseFactionToken` enumeration).
    pub is_implemented: bool,
}

// =============================================================================
// Canonical Registry (Single Source of Truth)
// =============================================================================

/// All 12 faction token definitions in canonical order (6 Elementalist, 6 Dark Crusaders).
pub const ALL_FACTION_TOKENS: &[FactionTokenDef] = &[
    FactionTokenDef {
        id: HEALING_HERBS,
        faction: Faction::Elementalist,
        copies: 2,
        phase_restriction: FactionTokenPhaseRestriction::NoCombat,
        is_implemented: false,
    },
    FactionTokenDef {
        id: ICE_SHARD,
        faction: Faction::Elementalist,
        copies: 2,
        phase_restriction: FactionTokenPhaseRestriction::CombatOnly,
        is_implemented: false,
    },
    FactionTokenDef {
        id: FIRE_GEM,
        faction: Faction::Elementalist,
        copies: 2,
        phase_restriction: FactionTokenPhaseRestriction::CombatOnly,
        is_implemented: false,
    },
    FactionTokenDef {
        id: MYSTICAL_MAP,
        faction: Faction::Elementalist,
        copies: 2,
        phase_restriction: FactionTokenPhaseRestriction::NoCombat,
        is_implemented: false,
    },
    FactionTokenDef {
        id: CLOAK_OF_SHIELDING,
        faction: Faction::Elementalist,
        copies: 2,
        phase_restriction: FactionTokenPhaseRestriction::CombatOnly,
        is_implemented: false,
    },
    FactionTokenDef {
        id: TOME_OF_RELEARNING,
        faction: Faction::Elementalist,
        copies: 2,
        phase_restriction: FactionTokenPhaseRestriction::None,
        is_implemented: false,
    },
    FactionTokenDef {
        id: VIAL_OF_TOXIN,
        faction: Faction::DarkCrusaders,
        copies: 2,
        phase_restriction: FactionTokenPhaseRestriction::CombatOnly,
        is_implemented: false,
    },
    FactionTokenDef {
        id: VAMPIRIC_CHALICE,
        faction: Faction::DarkCrusaders,
        copies: 2,
        phase_restriction: FactionTokenPhaseRestriction::None,
        is_implemented: false,
    },
    FactionTokenDef {
        id: GHOSTLY_ELIXIR,
        faction: Faction::DarkCrusaders,
        copies: 2,
        phase_restriction: FactionTokenPhaseRestriction::CombatOnly,
        is_implemented: false,
    },
    FactionTokenDef {
        id: STAFF_OF_CONCEALMENT,
        faction: Faction::DarkCrusaders,
        copies: 2,
        phase_restriction: FactionTokenPhaseRestriction::NoCombat,
        is_implemented: false,
    },
    FactionTokenDef {
        id: AMULET_OF_REAWAKENING,
        faction: Faction::DarkCrusaders,
        copies: 2,
        phase_restriction: FactionTokenPhaseRestriction::None,
        is_implemented: false,
    },
    FactionTokenDef {
        id: ORB_OF_TWILIGHT,
        faction: Faction::DarkCrusaders,
        copies: 2,
        phase_restriction: FactionTokenPhaseRestriction::None,
        is_implemented: false,
    },
];

/// Look up a faction token definition by ID.
pub fn get_faction_token(id: &str) -> Option<&'static FactionTokenDef> {
    ALL_FACTION_TOKENS.iter().find(|def| def.id == id)
}

/// Iterator over faction token definitions belonging to `faction` in canonical order.
pub fn all_faction_tokens_for(
    faction: Faction,
) -> impl Iterator<Item = &'static FactionTokenDef> {
    ALL_FACTION_TOKENS
        .iter()
        .filter(move |def| def.faction == faction)
}

// =============================================================================
// Pile Creation, Draw, & Discard
// =============================================================================

/// Create shuffled draw piles for both factions (12 tokens per faction, 24 total).
pub fn create_faction_token_piles(rng: &mut RngState) -> FactionTokenPiles {
    let mut piles = FactionTokenPiles::default();

    for faction in [Faction::Elementalist, Faction::DarkCrusaders] {
        let tokens = create_shuffled_pile(
            all_faction_tokens_for(faction).map(|def| (def.id, def.copies)),
            FactionTokenId::from,
            rng,
        );
        let (draw, _) = piles.piles_mut(faction);
        *draw = tokens;
    }

    piles
}

/// Draw the top faction token from `faction`'s draw pile.
///
/// If the draw pile is empty, reshuffles `faction`'s discard pile into its draw
/// pile and draws from the top. Returns `None` if both piles are empty.
pub fn draw_faction_token(
    piles: &mut FactionTokenPiles,
    faction: Faction,
    rng: &mut RngState,
) -> Option<FactionTokenId> {
    piles.draw_token(faction, rng)
}

/// Discard a used faction token to `faction`'s discard pile.
pub fn discard_faction_token(
    piles: &mut FactionTokenPiles,
    token_id: &FactionTokenId,
    faction: Faction,
) {
    piles.discard_token(faction, token_id);
}

// =============================================================================
// Tests
// =============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn registry_has_12_tokens_and_24_total_copies() {
        assert_eq!(ALL_FACTION_TOKENS.len(), 12);
        let mut total_copies = 0u32;
        let mut elementalist_copies = 0u32;
        let mut dark_crusaders_copies = 0u32;

        for def in ALL_FACTION_TOKENS {
            let looked_up =
                get_faction_token(def.id).unwrap_or_else(|| panic!("missing token: {}", def.id));
            assert_eq!(looked_up.id, def.id);
            assert_eq!(looked_up.faction, def.faction);
            assert_eq!(def.copies, 2);
            assert!(
                !def.is_implemented,
                "#526 keeps abilities unimplemented until #527"
            );
            total_copies += def.copies;
            match def.faction {
                Faction::Elementalist => elementalist_copies += def.copies,
                Faction::DarkCrusaders => dark_crusaders_copies += def.copies,
            }
        }

        assert_eq!(total_copies, 24);
        assert_eq!(elementalist_copies, 12);
        assert_eq!(dark_crusaders_copies, 12);
        let elementalist_ids: Vec<&str> = all_faction_tokens_for(Faction::Elementalist)
            .map(|def| def.id)
            .collect();
        let dark_crusaders_ids: Vec<&str> = all_faction_tokens_for(Faction::DarkCrusaders)
            .map(|def| def.id)
            .collect();
        assert_eq!(
            elementalist_ids,
            [
                HEALING_HERBS,
                ICE_SHARD,
                FIRE_GEM,
                MYSTICAL_MAP,
                CLOAK_OF_SHIELDING,
                TOME_OF_RELEARNING,
            ]
        );
        assert_eq!(
            dark_crusaders_ids,
            [
                VIAL_OF_TOXIN,
                VAMPIRIC_CHALICE,
                GHOSTLY_ELIXIR,
                STAFF_OF_CONCEALMENT,
                AMULET_OF_REAWAKENING,
                ORB_OF_TWILIGHT,
            ]
        );
        assert!(get_faction_token("unknown_token").is_none());
    }

    #[test]
    fn create_piles_produces_12_shuffled_tokens_per_faction() {
        let mut rng = RngState::new(42);
        let piles = create_faction_token_piles(&mut rng);
        assert_eq!(rng.counter, 22);
        assert_eq!(piles.elementalist_draw.len(), 12);
        assert_eq!(piles.dark_crusaders_draw.len(), 12);
        let expected_elementalist: Vec<FactionTokenId> = [
            HEALING_HERBS,
            FIRE_GEM,
            ICE_SHARD,
            CLOAK_OF_SHIELDING,
            MYSTICAL_MAP,
            ICE_SHARD,
            MYSTICAL_MAP,
            FIRE_GEM,
            TOME_OF_RELEARNING,
            HEALING_HERBS,
            CLOAK_OF_SHIELDING,
            TOME_OF_RELEARNING,
        ]
        .into_iter()
        .map(FactionTokenId::from)
        .collect();
        assert_eq!(piles.elementalist_draw, expected_elementalist);
        let expected_dark_crusaders: Vec<FactionTokenId> = [
            STAFF_OF_CONCEALMENT,
            GHOSTLY_ELIXIR,
            VIAL_OF_TOXIN,
            ORB_OF_TWILIGHT,
            AMULET_OF_REAWAKENING,
            AMULET_OF_REAWAKENING,
            VAMPIRIC_CHALICE,
            ORB_OF_TWILIGHT,
            STAFF_OF_CONCEALMENT,
            VIAL_OF_TOXIN,
            GHOSTLY_ELIXIR,
            VAMPIRIC_CHALICE,
        ]
        .into_iter()
        .map(FactionTokenId::from)
        .collect();
        assert_eq!(piles.dark_crusaders_draw, expected_dark_crusaders);
        assert!(piles.elementalist_discard.is_empty());
        assert!(piles.dark_crusaders_discard.is_empty());
    }

    #[test]
    fn draw_faction_token_reshuffles_discard_when_draw_empty_and_returns_none_when_both_empty() {
        let mut rng = RngState::new(7);
        let mut piles = create_faction_token_piles(&mut rng);

        // Exhaust Elementalist draw pile.
        for _ in 0..12 {
            assert!(draw_faction_token(&mut piles, Faction::Elementalist, &mut rng).is_some());
        }
        assert!(piles.elementalist_draw.is_empty());
        // Empty draw + empty discard -> None without error.
        assert!(draw_faction_token(&mut piles, Faction::Elementalist, &mut rng).is_none());

        // Discard 4 distinct tokens in a fixed order and reshuffle with a fixed seed
        // that produces a non-identity permutation, then assert the exact redrawn sequence.
        let discarded = [
            FactionTokenId::from(HEALING_HERBS),
            FactionTokenId::from(ICE_SHARD),
            FactionTokenId::from(FIRE_GEM),
            FactionTokenId::from(MYSTICAL_MAP),
        ];
        for token in &discarded {
            discard_faction_token(&mut piles, token, Faction::Elementalist);
        }
        assert_eq!(piles.elementalist_discard.len(), 4);

        let mut reshuffle_rng = RngState::new(42);
        let mut expected = discarded.to_vec();
        reshuffle_rng.shuffle(&mut expected);
        assert_ne!(
            expected, discarded,
            "Seed 42 must produce a non-identity shuffle"
        );

        let mut actual_rng = RngState::new(42);
        let mut redrawn = Vec::new();
        for _ in 0..4 {
            redrawn.push(
                draw_faction_token(&mut piles, Faction::Elementalist, &mut actual_rng).unwrap(),
            );
            assert!(piles.elementalist_discard.is_empty());
        }
        assert_eq!(redrawn, expected);
        assert_ne!(
            redrawn, discarded,
            "Must not return tokens in raw discard order"
        );
        assert!(piles.elementalist_draw.is_empty());
        assert!(draw_faction_token(&mut piles, Faction::Elementalist, &mut actual_rng).is_none());
    }
}
