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

/// Timing / symbol category from Reference Card 377/377 (including Healing Herbs errata).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FactionTokenCategory {
    /// Healing hand symbol (*Healing Herbs* — official errata from Influence head).
    Healing,
    /// Crossed swords symbol.
    Combat,
    /// Boot symbol.
    Movement,
    /// 4-pointed star symbol.
    Special,
}

/// Phase restriction for activating a faction token ability.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FactionTokenTiming {
    /// Usable on your turn outside combat (*Healing Herbs*, *Tome of Relearning*).
    NoCombat,
    /// Usable on your turn outside combat, not resting/rested/interacting (*Mystical Map*, *Staff of Concealment*).
    Movement,
    /// Usable in combat during attack/block phases (*Fire Gem*, *Ice Shard*).
    CombatAction,
    /// Usable in combat during attack phases (*Vial of Toxin*, *Ghostly Elixir*).
    CombatAttack,
    /// Usable in any combat phase including `AssignDamage` (*Cloak of Shielding*).
    AnyCombatPhase,
    /// Usable in any combat phase or immediately post-combat on the same turn (*Vampiric Chalice*).
    CombatOrPostCombat,
    /// Usable at any time on your turn, including combat and `AssignDamage` (*Amulet of Reawakening*, *Orb of Twilight*).
    AnyTurn,
}

/// Static definition of a Shades of Tezla faction token.
#[derive(Debug, Clone, Copy)]
pub struct FactionTokenDef {
    pub id: &'static str,
    pub faction: Faction,
    pub category: FactionTokenCategory,
    pub timing: FactionTokenTiming,
    pub copies: u32,
}

// =============================================================================
// Canonical Registry (Single Source of Truth)
// =============================================================================

/// All 12 faction token definitions in canonical order (6 Elementalist, 6 Dark Crusaders).
pub const ALL_FACTION_TOKENS: &[FactionTokenDef] = &[
    FactionTokenDef {
        id: HEALING_HERBS,
        faction: Faction::Elementalist,
        category: FactionTokenCategory::Healing,
        timing: FactionTokenTiming::NoCombat,
        copies: 2,
    },
    FactionTokenDef {
        id: ICE_SHARD,
        faction: Faction::Elementalist,
        category: FactionTokenCategory::Combat,
        timing: FactionTokenTiming::CombatAction,
        copies: 2,
    },
    FactionTokenDef {
        id: FIRE_GEM,
        faction: Faction::Elementalist,
        category: FactionTokenCategory::Combat,
        timing: FactionTokenTiming::CombatAction,
        copies: 2,
    },
    FactionTokenDef {
        id: MYSTICAL_MAP,
        faction: Faction::Elementalist,
        category: FactionTokenCategory::Movement,
        timing: FactionTokenTiming::Movement,
        copies: 2,
    },
    FactionTokenDef {
        id: CLOAK_OF_SHIELDING,
        faction: Faction::Elementalist,
        category: FactionTokenCategory::Combat,
        timing: FactionTokenTiming::AnyCombatPhase,
        copies: 2,
    },
    FactionTokenDef {
        id: TOME_OF_RELEARNING,
        faction: Faction::Elementalist,
        category: FactionTokenCategory::Special,
        timing: FactionTokenTiming::NoCombat,
        copies: 2,
    },
    FactionTokenDef {
        id: VIAL_OF_TOXIN,
        faction: Faction::DarkCrusaders,
        category: FactionTokenCategory::Combat,
        timing: FactionTokenTiming::CombatAttack,
        copies: 2,
    },
    FactionTokenDef {
        id: VAMPIRIC_CHALICE,
        faction: Faction::DarkCrusaders,
        category: FactionTokenCategory::Combat,
        timing: FactionTokenTiming::CombatOrPostCombat,
        copies: 2,
    },
    FactionTokenDef {
        id: GHOSTLY_ELIXIR,
        faction: Faction::DarkCrusaders,
        category: FactionTokenCategory::Combat,
        timing: FactionTokenTiming::CombatAttack,
        copies: 2,
    },
    FactionTokenDef {
        id: STAFF_OF_CONCEALMENT,
        faction: Faction::DarkCrusaders,
        category: FactionTokenCategory::Movement,
        timing: FactionTokenTiming::Movement,
        copies: 2,
    },
    FactionTokenDef {
        id: AMULET_OF_REAWAKENING,
        faction: Faction::DarkCrusaders,
        category: FactionTokenCategory::Special,
        timing: FactionTokenTiming::AnyTurn,
        copies: 2,
    },
    FactionTokenDef {
        id: ORB_OF_TWILIGHT,
        faction: Faction::DarkCrusaders,
        category: FactionTokenCategory::Special,
        timing: FactionTokenTiming::AnyTurn,
        copies: 2,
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
            total_copies += def.copies;
            match def.faction {
                Faction::Elementalist => elementalist_copies += def.copies,
                Faction::DarkCrusaders => dark_crusaders_copies += def.copies,
            }
        }

        assert_eq!(total_copies, 24);
        assert_eq!(elementalist_copies, 12);
        assert_eq!(dark_crusaders_copies, 12);
        let healing_herbs = get_faction_token(HEALING_HERBS).unwrap();
        assert_eq!(healing_herbs.category, FactionTokenCategory::Healing);
        assert_eq!(healing_herbs.timing, FactionTokenTiming::NoCombat);
        let cloak = get_faction_token(CLOAK_OF_SHIELDING).unwrap();
        assert_eq!(cloak.category, FactionTokenCategory::Combat);
        assert_eq!(cloak.timing, FactionTokenTiming::AnyCombatPhase);
        let amulet = get_faction_token(AMULET_OF_REAWAKENING).unwrap();
        assert_eq!(amulet.category, FactionTokenCategory::Special);
        assert_eq!(amulet.timing, FactionTokenTiming::AnyTurn);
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
            assert!(piles.draw_token(Faction::Elementalist, &mut rng).is_some());
        }
        assert!(piles.elementalist_draw.is_empty());
        // Empty draw + empty discard -> None without error.
        assert!(piles.draw_token(Faction::Elementalist, &mut rng).is_none());

        // Discard 4 distinct tokens in a fixed order and reshuffle with a fixed seed
        // that produces a non-identity permutation, then assert the exact redrawn sequence.
        let discarded = [
            FactionTokenId::from(HEALING_HERBS),
            FactionTokenId::from(ICE_SHARD),
            FactionTokenId::from(FIRE_GEM),
            FactionTokenId::from(MYSTICAL_MAP),
        ];
        for token in &discarded {
            piles.discard_token(Faction::Elementalist, token);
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
            redrawn.push(piles.draw_token(Faction::Elementalist, &mut actual_rng).unwrap());
            assert!(piles.elementalist_discard.is_empty());
        }
        assert_eq!(redrawn, expected);
        assert_ne!(
            redrawn, discarded,
            "Must not return tokens in raw discard order"
        );
        assert!(piles.elementalist_draw.is_empty());
        assert!(piles.draw_token(Faction::Elementalist, &mut actual_rng).is_none());
    }
}
