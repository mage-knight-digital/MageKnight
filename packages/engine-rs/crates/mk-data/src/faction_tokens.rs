//! Static Shades of Tezla Faction Token definitions and pile helpers.
//!
//! 12 unique tokens (6 Elementalist + 6 Dark Crusaders), 2 copies each = 24 total.
//! Token IDs are snake_case wire strings matching `#526` / `#527` and Reference Card 377/377.

use mk_types::enums::Faction;
use mk_types::ids::FactionTokenId;
use mk_types::rng::RngState;
use mk_types::state::FactionTokenPiles;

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

/// All 12 faction token IDs in canonical order.
pub const ALL_FACTION_TOKEN_IDS: &[&str] = &[
    HEALING_HERBS,
    ICE_SHARD,
    FIRE_GEM,
    MYSTICAL_MAP,
    CLOAK_OF_SHIELDING,
    TOME_OF_RELEARNING,
    VIAL_OF_TOXIN,
    VAMPIRIC_CHALICE,
    GHOSTLY_ELIXIR,
    STAFF_OF_CONCEALMENT,
    AMULET_OF_REAWAKENING,
    ORB_OF_TWILIGHT,
];

/// Elementalist faction token IDs (6 tokens, 2 copies each = 12).
pub const ELEMENTALIST_FACTION_TOKEN_IDS: &[&str] = &[
    HEALING_HERBS,
    ICE_SHARD,
    FIRE_GEM,
    MYSTICAL_MAP,
    CLOAK_OF_SHIELDING,
    TOME_OF_RELEARNING,
];

/// Dark Crusaders faction token IDs (6 tokens, 2 copies each = 12).
pub const DARK_CRUSADERS_FACTION_TOKEN_IDS: &[&str] = &[
    VIAL_OF_TOXIN,
    VAMPIRIC_CHALICE,
    GHOSTLY_ELIXIR,
    STAFF_OF_CONCEALMENT,
    AMULET_OF_REAWAKENING,
    ORB_OF_TWILIGHT,
];

/// Fame granted when discarding a faction token while interacting.
pub const FACTION_TOKEN_INTERACTION_FAME: u32 = 1;

/// Influence granted when discarding a faction token while interacting.
pub const FACTION_TOKEN_INTERACTION_INFLUENCE: u32 = 3;

// =============================================================================
// Token Definition Types
// =============================================================================

/// Functional category matching Reference Card 377/377 token symbol (+ Healing Herbs errata).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FactionTokenCategory {
    Combat,
    Movement,
    Healing,
    Special,
}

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
    pub name: &'static str,
    pub faction: Faction,
    pub copies: u32,
    pub category: FactionTokenCategory,
    pub phase_restriction: FactionTokenPhaseRestriction,
    /// Whether this token's ability is implemented (`false` skips `UseFactionToken` enumeration).
    pub is_implemented: bool,
}

// =============================================================================
// Registry
// =============================================================================

static DEF_HEALING_HERBS: FactionTokenDef = FactionTokenDef {
    id: HEALING_HERBS,
    name: "Healing Herbs",
    faction: Faction::Elementalist,
    copies: 2,
    category: FactionTokenCategory::Healing,
    phase_restriction: FactionTokenPhaseRestriction::NoCombat,
    is_implemented: false,
};

static DEF_ICE_SHARD: FactionTokenDef = FactionTokenDef {
    id: ICE_SHARD,
    name: "Ice Shard",
    faction: Faction::Elementalist,
    copies: 2,
    category: FactionTokenCategory::Combat,
    phase_restriction: FactionTokenPhaseRestriction::CombatOnly,
    is_implemented: false,
};

static DEF_FIRE_GEM: FactionTokenDef = FactionTokenDef {
    id: FIRE_GEM,
    name: "Fire Gem",
    faction: Faction::Elementalist,
    copies: 2,
    category: FactionTokenCategory::Combat,
    phase_restriction: FactionTokenPhaseRestriction::CombatOnly,
    is_implemented: false,
};

static DEF_MYSTICAL_MAP: FactionTokenDef = FactionTokenDef {
    id: MYSTICAL_MAP,
    name: "Mystical Map",
    faction: Faction::Elementalist,
    copies: 2,
    category: FactionTokenCategory::Movement,
    phase_restriction: FactionTokenPhaseRestriction::NoCombat,
    is_implemented: false,
};

static DEF_CLOAK_OF_SHIELDING: FactionTokenDef = FactionTokenDef {
    id: CLOAK_OF_SHIELDING,
    name: "Cloak of Shielding",
    faction: Faction::Elementalist,
    copies: 2,
    category: FactionTokenCategory::Combat,
    phase_restriction: FactionTokenPhaseRestriction::CombatOnly,
    is_implemented: false,
};

static DEF_TOME_OF_RELEARNING: FactionTokenDef = FactionTokenDef {
    id: TOME_OF_RELEARNING,
    name: "Tome of Relearning",
    faction: Faction::Elementalist,
    copies: 2,
    category: FactionTokenCategory::Special,
    phase_restriction: FactionTokenPhaseRestriction::None,
    is_implemented: false,
};

static DEF_VIAL_OF_TOXIN: FactionTokenDef = FactionTokenDef {
    id: VIAL_OF_TOXIN,
    name: "Vial of Toxin",
    faction: Faction::DarkCrusaders,
    copies: 2,
    category: FactionTokenCategory::Combat,
    phase_restriction: FactionTokenPhaseRestriction::CombatOnly,
    is_implemented: false,
};

static DEF_VAMPIRIC_CHALICE: FactionTokenDef = FactionTokenDef {
    id: VAMPIRIC_CHALICE,
    name: "Vampiric Chalice",
    faction: Faction::DarkCrusaders,
    copies: 2,
    category: FactionTokenCategory::Combat,
    phase_restriction: FactionTokenPhaseRestriction::None,
    is_implemented: false,
};

static DEF_GHOSTLY_ELIXIR: FactionTokenDef = FactionTokenDef {
    id: GHOSTLY_ELIXIR,
    name: "Ghostly Elixir",
    faction: Faction::DarkCrusaders,
    copies: 2,
    category: FactionTokenCategory::Combat,
    phase_restriction: FactionTokenPhaseRestriction::CombatOnly,
    is_implemented: false,
};

static DEF_STAFF_OF_CONCEALMENT: FactionTokenDef = FactionTokenDef {
    id: STAFF_OF_CONCEALMENT,
    name: "Staff of Concealment",
    faction: Faction::DarkCrusaders,
    copies: 2,
    category: FactionTokenCategory::Movement,
    phase_restriction: FactionTokenPhaseRestriction::NoCombat,
    is_implemented: false,
};

static DEF_AMULET_OF_REAWAKENING: FactionTokenDef = FactionTokenDef {
    id: AMULET_OF_REAWAKENING,
    name: "Amulet of Reawakening",
    faction: Faction::DarkCrusaders,
    copies: 2,
    category: FactionTokenCategory::Special,
    phase_restriction: FactionTokenPhaseRestriction::None,
    is_implemented: false,
};

static DEF_ORB_OF_TWILIGHT: FactionTokenDef = FactionTokenDef {
    id: ORB_OF_TWILIGHT,
    name: "Orb of Twilight",
    faction: Faction::DarkCrusaders,
    copies: 2,
    category: FactionTokenCategory::Special,
    phase_restriction: FactionTokenPhaseRestriction::None,
    is_implemented: false,
};

/// Look up a faction token definition by ID.
pub fn get_faction_token(id: &str) -> Option<&'static FactionTokenDef> {
    match id {
        HEALING_HERBS => Some(&DEF_HEALING_HERBS),
        ICE_SHARD => Some(&DEF_ICE_SHARD),
        FIRE_GEM => Some(&DEF_FIRE_GEM),
        MYSTICAL_MAP => Some(&DEF_MYSTICAL_MAP),
        CLOAK_OF_SHIELDING => Some(&DEF_CLOAK_OF_SHIELDING),
        TOME_OF_RELEARNING => Some(&DEF_TOME_OF_RELEARNING),
        VIAL_OF_TOXIN => Some(&DEF_VIAL_OF_TOXIN),
        VAMPIRIC_CHALICE => Some(&DEF_VAMPIRIC_CHALICE),
        GHOSTLY_ELIXIR => Some(&DEF_GHOSTLY_ELIXIR),
        STAFF_OF_CONCEALMENT => Some(&DEF_STAFF_OF_CONCEALMENT),
        AMULET_OF_REAWAKENING => Some(&DEF_AMULET_OF_REAWAKENING),
        ORB_OF_TWILIGHT => Some(&DEF_ORB_OF_TWILIGHT),
        _ => None,
    }
}

/// All faction token IDs belonging to a faction in canonical order.
pub fn all_faction_tokens_for(faction: Faction) -> &'static [&'static str] {
    match faction {
        Faction::Elementalist => ELEMENTALIST_FACTION_TOKEN_IDS,
        Faction::DarkCrusaders => DARK_CRUSADERS_FACTION_TOKEN_IDS,
    }
}

// =============================================================================
// Pile Creation, Draw, & Discard
// =============================================================================

fn get_draw_pile_mut(piles: &mut FactionTokenPiles, faction: Faction) -> &mut Vec<FactionTokenId> {
    match faction {
        Faction::Elementalist => &mut piles.elementalist_draw,
        Faction::DarkCrusaders => &mut piles.dark_crusaders_draw,
    }
}

fn get_discard_pile_mut(
    piles: &mut FactionTokenPiles,
    faction: Faction,
) -> &mut Vec<FactionTokenId> {
    match faction {
        Faction::Elementalist => &mut piles.elementalist_discard,
        Faction::DarkCrusaders => &mut piles.dark_crusaders_discard,
    }
}

/// Create shuffled draw piles for both factions (12 tokens per faction, 24 total).
pub fn create_faction_token_piles(rng: &mut RngState) -> FactionTokenPiles {
    let mut piles = FactionTokenPiles::default();

    for faction in [Faction::Elementalist, Faction::DarkCrusaders] {
        let mut tokens = Vec::new();
        for &id in all_faction_tokens_for(faction) {
            let copies = get_faction_token(id).map(|def| def.copies).unwrap_or(2);
            for _ in 0..copies {
                tokens.push(FactionTokenId::from(id));
            }
        }
        rng.shuffle(&mut tokens);
        *get_draw_pile_mut(&mut piles, faction) = tokens;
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
    let draw = get_draw_pile_mut(piles, faction);
    if !draw.is_empty() {
        return Some(draw.remove(0));
    }

    let discard = get_discard_pile_mut(piles, faction);
    if discard.is_empty() {
        return None;
    }

    let mut reshuffled = std::mem::take(discard);
    rng.shuffle(&mut reshuffled);

    let draw = get_draw_pile_mut(piles, faction);
    *draw = reshuffled;

    if draw.is_empty() {
        None
    } else {
        Some(draw.remove(0))
    }
}

/// Discard a used faction token to `faction`'s discard pile.
pub fn discard_faction_token(
    piles: &mut FactionTokenPiles,
    token_id: &FactionTokenId,
    faction: Faction,
) {
    get_discard_pile_mut(piles, faction).push(token_id.clone());
}

// =============================================================================
// Tests
// =============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn registry_has_12_tokens_and_24_total_copies() {
        assert_eq!(ALL_FACTION_TOKEN_IDS.len(), 12);
        let mut total_copies = 0u32;
        let mut elementalist_copies = 0u32;
        let mut dark_crusaders_copies = 0u32;

        for &id in ALL_FACTION_TOKEN_IDS {
            let def = get_faction_token(id).unwrap_or_else(|| panic!("missing token: {id}"));
            assert_eq!(def.id, id);
            assert_eq!(def.copies, 2);
            assert!(!def.is_implemented, "#526 keeps abilities unimplemented until #527");
            total_copies += def.copies;
            match def.faction {
                Faction::Elementalist => elementalist_copies += def.copies,
                Faction::DarkCrusaders => dark_crusaders_copies += def.copies,
            }
        }

        assert_eq!(total_copies, 24);
        assert_eq!(elementalist_copies, 12);
        assert_eq!(dark_crusaders_copies, 12);
        assert_eq!(all_faction_tokens_for(Faction::Elementalist).len(), 6);
        assert_eq!(all_faction_tokens_for(Faction::DarkCrusaders).len(), 6);
        assert!(get_faction_token("unknown_token").is_none());
    }

    #[test]
    fn create_piles_produces_12_shuffled_tokens_per_faction() {
        let mut rng = RngState::new(42);
        let piles = create_faction_token_piles(&mut rng);
        assert_eq!(piles.elementalist_draw.len(), 12);
        assert_eq!(piles.dark_crusaders_draw.len(), 12);
        assert!(piles.elementalist_discard.is_empty());
        assert!(piles.dark_crusaders_discard.is_empty());
    }

    #[test]
    fn draw_faction_token_reshuffles_discard_when_draw_empty_and_returns_none_when_both_empty() {
        let mut rng = RngState::new(7);
        let mut piles = create_faction_token_piles(&mut rng);

        // Exhaust Elementalist draw pile.
        let mut drawn = Vec::new();
        for _ in 0..12 {
            drawn.push(draw_faction_token(&mut piles, Faction::Elementalist, &mut rng).unwrap());
        }
        assert!(piles.elementalist_draw.is_empty());
        // Empty draw + empty discard -> None without error.
        assert!(draw_faction_token(&mut piles, Faction::Elementalist, &mut rng).is_none());

        // Discard 2 tokens, draw should reshuffle discard into draw and yield one.
        discard_faction_token(&mut piles, &drawn[0], Faction::Elementalist);
        discard_faction_token(&mut piles, &drawn[1], Faction::Elementalist);
        assert_eq!(piles.elementalist_discard.len(), 2);

        let redrawn = draw_faction_token(&mut piles, Faction::Elementalist, &mut rng).unwrap();
        assert!(redrawn == drawn[0] || redrawn == drawn[1]);
        assert!(piles.elementalist_discard.is_empty());
        assert_eq!(piles.elementalist_draw.len(), 1);
    }
}
