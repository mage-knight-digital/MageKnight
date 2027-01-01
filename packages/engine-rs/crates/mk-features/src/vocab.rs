//! Entity vocabularies for RL embedding layers.
//!
//! Each vocabulary maps known string IDs to integer indices (`u16`).
//! Index 0 is always reserved for unknown/unseen values (`<UNK>`).
//! Vocabularies lazily sort and verify uniqueness once via `LazyLock`, then
//! answer string lookups with binary search in O(log n).
//!
//! Game-entity vocabularies (`CARD`, `UNIT`, `ENEMY`, `SKILL`) derive directly
//! from `mk-data` canonical ID helpers; closed-enum vocabularies (`TERRAIN`,
//! `SITE`) derive from `mk-types::enums` and expose O(1) exhaustive-match
//! encoders (`encode_terrain`, `encode_site_type`).

use std::sync::LazyLock;

use mk_types::enums::{ALL_SITE_TYPES, ALL_TERRAINS, SiteType, Terrain};

/// Monotonic version of the RL vocabulary schema (entry membership and sorted index layout).
///
/// - v1: pre-card-refactor vocabularies
/// - v2: card end-turn effect refactor (`#1186`)
/// - v3: checkpoint boundary for revealed map enemy fix (`#1211`)
/// - v4: removed legacy unused action-type, source, and mode rows (`#1253`)
/// - v5: Shades of Tezla faction token core actions & sources (`#526`)
/// - v6: Volkare attack decisions, sources and pending mode (`#489`)
/// - v7: Krang Master of Chaos free start-of-turn rotation (`#1474`)
/// - v8: Krang skill flip-back action & sources (`#1473`)
/// - v9: Shades of Tezla location overlay site types (`#520`)
/// - v10: multi-hex rampaging challenge actions, mode, and sources (`#1027`)
/// - v11: Maze & Labyrinth path commitment and abandon actions & sources (`#532`)
/// - v12: Pursuit enemy ability actions, mode, and sources (`#515`)
/// - v13: Control Over the Offers solo variant action, mode, and source (`#502`)
/// - v14: Shades of Tezla faction leader enemy IDs (`#529`)
/// - v15: Druid Nights magical glade activation and incantation actions & sources (`#463`)
/// - v16: Dungeon Lords secret site placement & underground travel actions, mode, and sources (`#464`)
/// - v17: PvP initiation & Defender Attendance actions, mode, and sources (`#452`, `#453`)
/// - v18: PvP Melee artifact stealing & forced retreat actions and sources (`#457`)
/// - v19: Shades of Tezla Starting at a Higher Level draft action, mode, and sources (`#546`)
/// - v20: Volkare Cooperative Combat (Assault & Defense) actions, mode, and sources (`#491`)
/// - v21: Volkare's Camp variant actions & sources (`AddRegularUnitToOffer`, `PursueStragglers`, `#499`)
/// - v22: Lost Legion Magical Seals `RemoveMagicalSeal` action and sources (`#503`)
/// - v23: Lost Legion Ghostly Attacks `ResolveGhostlyAttack` action, mode, and sources (`#505`)
/// - v24: Lost Legion Envy & Pity `ResolvePityWound` action, mode, and sources (`#504`)
/// - v25: Shades of Tezla Realm of the Dead SealGraveyard action and source (`#538`)
/// - v26: Shades of Tezla The Hidden Valley FreeExplore mode, SkipFreeExplore action and source (`#542`)
/// - v27: Interactive Combat variant `SelectInteractiveCombatColor` action, mode, and source (`#488`)
/// - v28: Auctioning the Heroes `PickAuctionHero`, `BidHeroAuction`, `PassHeroAuction`, mode, and sources (`#475`)
/// - v29: Drafting at the Start variant InitialAaDraft & DraftedAaDeckInsert actions, modes, and sources (`#493`)
/// - v30: Action Upgrades deck-building variant action, mode, and sources (`#492`)
/// - v31: dedicated pooled healing action types and sources (`#1845`)
pub const FEATURE_VOCABULARY_VERSION: u32 = 31;

pub(crate) const ACTION_SPEND_HEALING_ON_HERO: &str = "SPEND_HEALING_ON_HERO";
pub(crate) const ACTION_SPEND_HEALING_ON_UNIT: &str = "SPEND_HEALING_ON_UNIT";
pub(crate) const SOURCE_NORMAL_HEALING_POOL_HERO: &str = "normal.healing_pool.hero";
pub(crate) const SOURCE_NORMAL_HEALING_POOL_UNIT: &str = "normal.healing_pool.unit";

pub(crate) const ACTION_RESOLVE_ACTION_UPGRADES: &str = "RESOLVE_ACTION_UPGRADES";
pub(crate) const MODE_PENDING_ACTION_UPGRADES: &str = "pending_action_upgrades";
pub(crate) const SOURCE_ACTION_UPGRADES_PICK_AA: &str = "action_upgrades.pick_aa";
pub(crate) const SOURCE_ACTION_UPGRADES_THROW_AWAY: &str = "action_upgrades.throw_away";
pub(crate) const SOURCE_ACTION_UPGRADES_SKIP: &str = "action_upgrades.skip";

pub(crate) const ACTION_SELECT_INTERACTIVE_COMBAT_COLOR: &str = "SELECT_INTERACTIVE_COMBAT_COLOR";
pub(crate) const MODE_INTERACTIVE_COMBAT_SELECTION: &str = "interactive_combat_selection";
pub(crate) const SOURCE_COMBAT_INTERACTIVE_SELECT_COLOR: &str = "combat.interactive.select_color";

pub(crate) const ACTION_RESOLVE_INITIAL_AA_DRAFT: &str = "RESOLVE_INITIAL_AA_DRAFT";
pub(crate) const ACTION_RESOLVE_DRAFTED_AA_INSERT: &str = "RESOLVE_DRAFTED_AA_INSERT";
pub(crate) const MODE_PENDING_INITIAL_AA_DRAFT: &str = "pending_initial_aa_draft";
pub(crate) const MODE_PENDING_DRAFTED_AA_INSERT: &str = "pending_drafted_aa_insert";
pub(crate) const SOURCE_INITIAL_AA_DRAFT_CARD: &str = "initial_aa_draft.card";
pub(crate) const SOURCE_DRAFTED_AA_INSERT_CARD: &str = "drafted_aa_insert.card";

pub(crate) const ACTION_SKIP_FREE_EXPLORE: &str = "SKIP_FREE_EXPLORE";
pub(crate) const MODE_PENDING_FREE_EXPLORE: &str = "pending_free_explore";
pub(crate) const SOURCE_FREE_EXPLORE_SKIP: &str = "free_explore.skip";

pub(crate) const ACTION_SEAL_GRAVEYARD: &str = "SEAL_GRAVEYARD";
pub(crate) const SOURCE_SEAL_GRAVEYARD: &str = "normal.site.seal_graveyard";

pub(crate) const ACTION_PICK_AUCTION_HERO: &str = "PICK_AUCTION_HERO";
pub(crate) const ACTION_BID_HERO_AUCTION: &str = "BID_HERO_AUCTION";
pub(crate) const ACTION_PASS_HERO_AUCTION: &str = "PASS_HERO_AUCTION";
pub(crate) const MODE_HERO_AUCTION: &str = "hero_auction";
pub(crate) const SOURCE_HERO_AUCTION_PICK: &str = "hero_auction.pick";
pub(crate) const SOURCE_HERO_AUCTION_BID: &str = "hero_auction.bid";
pub(crate) const SOURCE_HERO_AUCTION_PASS: &str = "hero_auction.pass";

pub(crate) const ACTION_RESOLVE_GHOSTLY_ATTACK: &str = "RESOLVE_GHOSTLY_ATTACK";
pub(crate) const MODE_PENDING_GHOSTLY_ATTACK: &str = "pending_ghostly_attack";
pub(crate) const SOURCE_GHOSTLY_ATTACK_FULL_TURN: &str = "ghostly_attack.full_turn";
pub(crate) const SOURCE_GHOSTLY_ATTACK_LIMITED: &str = "ghostly_attack.limited";
pub(crate) const ACTION_RESOLVE_PITY_WOUND: &str = "RESOLVE_PITY_WOUND";
pub(crate) const MODE_PENDING_PITY_WOUND: &str = "pending_pity_wound";
pub(crate) const SOURCE_PITY_WOUND_REMOVE: &str = "pity_wound.remove";
pub(crate) const SOURCE_PITY_WOUND_SKIP: &str = "pity_wound.skip";

pub(crate) const ACTION_ADD_REGULAR_UNIT_TO_OFFER: &str = "ADD_REGULAR_UNIT_TO_OFFER";
pub(crate) const ACTION_PURSUE_STRAGGLERS: &str = "PURSUE_STRAGGLERS";
pub(crate) const SOURCE_ADD_REGULAR_UNIT_TO_OFFER: &str = "normal.site.add_regular_unit_to_offer";
pub(crate) const SOURCE_PURSUE_STRAGGLERS: &str = "normal.site.pursue_stragglers";

pub(crate) const ACTION_CANCEL_VOLKARE_COOP: &str = "CANCEL_VOLKARE_COOP";
pub(crate) const ACTION_DECLINE_VOLKARE_COOP_DEFENSE: &str = "DECLINE_VOLKARE_COOP_DEFENSE";
pub(crate) const ACTION_PROPOSE_VOLKARE_COOP: &str = "PROPOSE_VOLKARE_COOP";
pub(crate) const ACTION_RESPOND_TO_VOLKARE_COOP: &str = "RESPOND_TO_VOLKARE_COOP";
pub(crate) const MODE_PENDING_VOLKARE_COOP: &str = "pending_volkare_coop";
pub(crate) const SOURCE_VOLKARE_COOP_CANCEL: &str = "volkare_coop.cancel";
pub(crate) const SOURCE_VOLKARE_COOP_DECLINE_DEFENSE: &str = "volkare_coop.decline_defense";
pub(crate) const SOURCE_VOLKARE_COOP_PROPOSE: &str = "volkare_coop.propose";
pub(crate) const SOURCE_VOLKARE_COOP_RESPOND: &str = "volkare_coop.respond";

pub(crate) const ACTION_REMOVE_MAGICAL_SEAL: &str = "REMOVE_MAGICAL_SEAL";
pub(crate) const SOURCE_COMBAT_REMOVE_MAGICAL_SEAL: &str = "combat.remove_magical_seal";
pub(crate) const SOURCE_NORMAL_REMOVE_MAGICAL_SEAL: &str = "normal.remove_magical_seal";

pub(crate) const ACTION_RESOLVE_HIGHER_LEVEL_DRAFT: &str = "RESOLVE_HIGHER_LEVEL_DRAFT";
pub(crate) const MODE_PENDING_HIGHER_LEVEL_DRAFT: &str = "pending_higher_level_draft";
pub(crate) const SOURCE_HIGHER_LEVEL_DRAFT_CLAIM_AA: &str = "higher_level_draft.claim_aa";
pub(crate) const SOURCE_HIGHER_LEVEL_DRAFT_BUY_AA: &str = "higher_level_draft.buy_aa";
pub(crate) const SOURCE_HIGHER_LEVEL_DRAFT_BUY_UNIT: &str = "higher_level_draft.buy_unit";
pub(crate) const SOURCE_HIGHER_LEVEL_DRAFT_BUY_SPELL: &str = "higher_level_draft.buy_spell";
pub(crate) const SOURCE_HIGHER_LEVEL_DRAFT_BUY_ARTIFACT: &str = "higher_level_draft.buy_artifact";
pub(crate) const SOURCE_HIGHER_LEVEL_DRAFT_BUY_CRYSTAL: &str = "higher_level_draft.buy_crystal";
pub(crate) const SOURCE_HIGHER_LEVEL_DRAFT_FINISH: &str = "higher_level_draft.finish";

pub(crate) const ACTION_CHOOSE_PVP_ATTENDANCE: &str = "CHOOSE_PVP_ATTENDANCE";
pub(crate) const ACTION_FORCE_PVP_RETREAT: &str = "FORCE_PVP_RETREAT";
pub(crate) const ACTION_INITIATE_PVP: &str = "INITIATE_PVP";
pub(crate) const ACTION_STEAL_PVP_ARTIFACT: &str = "STEAL_PVP_ARTIFACT";
pub(crate) const MODE_PVP_DEFENDER_ATTENDANCE: &str = "pvp_defender_attendance";
pub(crate) const SOURCE_NORMAL_PVP_INITIATE: &str = "normal.pvp.initiate";
pub(crate) const SOURCE_PVP_ATTENDANCE_FULL: &str = "pvp.attendance.full";
pub(crate) const SOURCE_PVP_ATTENDANCE_PARTIAL: &str = "pvp.attendance.partial";
pub(crate) const SOURCE_PVP_MELEE_FORCE_RETREAT: &str = "pvp.melee.force_retreat";
pub(crate) const SOURCE_PVP_MELEE_STEAL_DISCARD: &str = "pvp.melee.steal_artifact.discard";
pub(crate) const SOURCE_PVP_MELEE_STEAL_PLAY_AREA: &str = "pvp.melee.steal_artifact.play_area";
pub(crate) const SOURCE_PVP_MELEE_STEAL_WOUNDED_UNIT: &str = "pvp.melee.steal_artifact.wounded_unit";

pub(crate) const ACTION_ACTIVATE_MAGICAL_GLADE: &str = "ACTIVATE_MAGICAL_GLADE";
pub(crate) const ACTION_ABANDON_MAZE_ENTRY: &str = "ABANDON_MAZE_ENTRY";
pub(crate) const ACTION_ADD_RAMPAGING_HEX: &str = "ADD_RAMPAGING_HEX";
pub(crate) const ACTION_CONFIRM_RAMPAGING_CHALLENGE: &str = "CONFIRM_RAMPAGING_CHALLENGE";
pub(crate) const ACTION_END_MOVEMENT: &str = "END_MOVEMENT";
pub(crate) const ACTION_ENTER_MAZE_PATH: &str = "ENTER_MAZE_PATH";
pub(crate) const ACTION_RESOLVE_CONTROL_OVER_OFFERS: &str = "RESOLVE_CONTROL_OVER_OFFERS";
pub(crate) const ACTION_RESOLVE_PURSUIT_MOVE: &str = "RESOLVE_PURSUIT_MOVE";
pub(crate) const ACTION_RESOLVE_VOLKARE_ATTACK: &str = "RESOLVE_VOLKARE_ATTACK";
pub(crate) const ACTION_ROTATE_MASTER_OF_CHAOS_FREE: &str = "ROTATE_MASTER_OF_CHAOS_FREE";
pub(crate) const ACTION_SELECT_SECRET_SITE_HEX: &str = "SELECT_SECRET_SITE_HEX";
pub(crate) const ACTION_UNDERGROUND_TRAVEL: &str = "UNDERGROUND_TRAVEL";
pub(crate) const ACTION_FLIP_SKILL_BACK: &str = "FLIP_SKILL_BACK";
pub(crate) const ACTION_PERFORM_INCANTATION: &str = "PERFORM_INCANTATION";
pub(crate) const MODE_PENDING_CONTROL_OVER_OFFERS: &str = "pending_control_over_offers";
pub(crate) const MODE_PENDING_PURSUIT_MOVE_CHOICE: &str = "pending_pursuit_move_choice";
pub(crate) const MODE_PENDING_RAMPAGING_CHALLENGE: &str = "pending_rampaging_challenge";
pub(crate) const MODE_PENDING_SELECT_SECRET_SITE_HEX: &str = "pending_select_secret_site_hex";
pub(crate) const MODE_PENDING_VOLKARE_ATTACK: &str = "pending_volkare_attack";
pub(crate) const SOURCE_CONTROL_OVER_OFFERS_RESOLVE: &str = "control_over_offers.resolve";
pub(crate) const SOURCE_NORMAL_END_MOVEMENT: &str = "normal.end_movement";
pub(crate) const SOURCE_NORMAL_UNDERGROUND_TRAVEL: &str = "normal.underground_travel";
pub(crate) const SOURCE_PURSUIT_MOVE_CHOICE: &str = "pursuit.move_choice";
pub(crate) const SOURCE_RAMPAGING_CHALLENGE_ADD: &str = "rampaging_challenge.add";
pub(crate) const SOURCE_RAMPAGING_CHALLENGE_CONFIRM: &str = "rampaging_challenge.confirm";
pub(crate) const SOURCE_SECRET_SITE_HEX_CHOICE: &str = "secret_site.select_hex";
pub(crate) const SOURCE_VOLKARE_FLEE: &str = "volkare_attack.flee";
pub(crate) const SOURCE_VOLKARE_FULL_TURN: &str = "volkare_attack.full_turn";
pub(crate) const SOURCE_VOLKARE_LIMITED: &str = "volkare_attack.limited";
pub(crate) const SOURCE_ROTATE_MASTER_OF_CHAOS_FREE: &str = "normal.skills.rotate_master_of_chaos_free";
pub(crate) const SOURCE_COMBAT_FLIP_SKILL_BACK: &str = "combat.skills.flip_back";
pub(crate) const SOURCE_NORMAL_FLIP_SKILL_BACK: &str = "normal.skills.flip_back";
pub(crate) const SOURCE_MAZE_ABANDON: &str = "normal.site.maze_abandon";
pub(crate) const SOURCE_MAZE_PATH: &str = "normal.site.maze_path";
pub(crate) const SOURCE_ACTIVATE_MAGICAL_GLADE: &str = "normal.site.activate_magical_glade";
pub(crate) const SOURCE_PERFORM_INCANTATION: &str = "normal.site.perform_incantation";

/// Stable external name for the card vocabulary.
pub const CARD_VOCAB_NAME: &str = "card";
/// Stable external name for the unit vocabulary.
pub const UNIT_VOCAB_NAME: &str = "unit";
/// Stable external name for the enemy vocabulary.
pub const ENEMY_VOCAB_NAME: &str = "enemy";
/// Stable external name for the action-type vocabulary.
pub const ACTION_TYPE_VOCAB_NAME: &str = "action_type";
/// Stable external name for the mode vocabulary.
pub const MODE_VOCAB_NAME: &str = "mode";
/// Stable external name for the source vocabulary.
pub const SOURCE_VOCAB_NAME: &str = "source";
/// Stable external name for the site vocabulary.
pub const SITE_VOCAB_NAME: &str = "site";
/// Stable external name for the terrain vocabulary.
pub const TERRAIN_VOCAB_NAME: &str = "terrain";
/// Stable external name for the skill vocabulary.
pub const SKILL_VOCAB_NAME: &str = "skill";

/// A vocabulary mapping string IDs → `u16` indices for `nn.Embedding` lookups.
///
/// Index 0 is always `<UNK>`. Known values are indexed `1..=N`.
pub struct Vocabulary {
    /// Name for debugging and error messages.
    pub name: &'static str,
    /// Lazily sorted, uniqueness-verified entries. Position in this slice + 1 = vocab index.
    entries: LazyLock<Vec<&'static str>>,
}

impl Vocabulary {
    /// Create a vocabulary from a lazy initializer function.
    ///
    /// Callers should route initialization through `build_sorted_unique` (as `define_vocab!`
    /// does) so entries are lexicographically sorted and checked for strict uniqueness.
    pub const fn from_lazy(name: &'static str, init: fn() -> Vec<&'static str>) -> Self {
        Self {
            name,
            entries: LazyLock::new(init),
        }
    }

    /// Encode a string to its vocabulary index. Returns 0 (`<UNK>`) for unknown values.
    pub fn encode(&self, value: &str) -> u16 {
        match self.entries.binary_search(&value) {
            Ok(idx) => (idx + 1) as u16,
            Err(_) => 0,
        }
    }

    /// Total vocabulary size including the `<UNK>` token at index 0.
    pub fn size(&self) -> usize {
        self.entries.len() + 1
    }

    /// Known values in encoded index order (excluding `<UNK>`).
    pub fn values(&self) -> &[&'static str] {
        self.entries.as_slice()
    }

    /// Check if a value is in the vocabulary.
    pub fn contains(&self, value: &str) -> bool {
        self.entries.binary_search(&value).is_ok()
    }

    /// Get the string for a given index, or `None` if out of range or `<UNK>`.
    pub fn decode(&self, index: u16) -> Option<&'static str> {
        if index == 0 || index as usize > self.entries.len() {
            None
        } else {
            Some(self.entries[index as usize - 1])
        }
    }
}

fn build_sorted_unique(name: &'static str, mut entries: Vec<&'static str>) -> Vec<&'static str> {
    entries.sort_unstable();
    for window in entries.windows(2) {
        assert!(
            window[0] < window[1],
            "vocabulary '{name}' contains duplicate entry '{}'",
            window[0],
        );
    }
    entries
}

/// Define a static `Vocabulary` from a single source (builder function or literal list).
/// Sorting and strict duplicate detection run once on first access via `LazyLock`.
macro_rules! define_vocab {
    ($name:ident, $display:expr, fn: $builder:expr $(,)?) => {
        pub static $name: Vocabulary = Vocabulary::from_lazy($display, || {
            build_sorted_unique($display, ($builder)())
        });
    };
    ($name:ident, $display:expr, [$($entry:expr),* $(,)?]) => {
        pub static $name: Vocabulary = Vocabulary::from_lazy($display, || {
            build_sorted_unique($display, vec![$($entry),*])
        });
    };
}

// =============================================================================
// Game-entity vocabularies (derived from mk-data canonical ID exports)
// =============================================================================

fn card_vocab_entries() -> Vec<&'static str> {
    mk_data::cards::all_card_ids()
        .into_iter()
        .chain(mk_data::tactics::all_tactic_ids())
        .collect()
}

define_vocab!(CARD_VOCAB, CARD_VOCAB_NAME, fn: card_vocab_entries);
define_vocab!(UNIT_VOCAB, UNIT_VOCAB_NAME, fn: mk_data::units::all_unit_ids);
define_vocab!(ENEMY_VOCAB, ENEMY_VOCAB_NAME, fn: || {
    let mut ids = mk_data::enemies::all_enemy_ids();
    ids.extend_from_slice(mk_data::faction_leaders::ALL_FACTION_LEADER_IDS);
    ids
});
define_vocab!(SKILL_VOCAB, SKILL_VOCAB_NAME, fn: mk_data::skills::all_skill_ids);

// =============================================================================
// Closed-enum vocabularies (derived from mk-types::enums with O(1) lookup)
// =============================================================================

define_vocab!(SITE_VOCAB, SITE_VOCAB_NAME, fn: || {
    ALL_SITE_TYPES.into_iter().map(SiteType::as_str).collect()
});

define_vocab!(TERRAIN_VOCAB, TERRAIN_VOCAB_NAME, fn: || {
    ALL_TERRAINS.into_iter().map(Terrain::as_str).collect()
});

const fn terrain_ordinal(terrain: Terrain) -> usize {
    match terrain {
        Terrain::Plains => 0,
        Terrain::Hills => 1,
        Terrain::Forest => 2,
        Terrain::Wasteland => 3,
        Terrain::Desert => 4,
        Terrain::Swamp => 5,
        Terrain::Lake => 6,
        Terrain::Mountain => 7,
        Terrain::Ocean => 8,
    }
}

static TERRAIN_INDEX_TABLE: LazyLock<[u16; ALL_TERRAINS.len()]> = LazyLock::new(|| {
    let mut table = [0u16; ALL_TERRAINS.len()];
    for terrain in ALL_TERRAINS {
        let ord = terrain_ordinal(terrain);
        assert_eq!(table[ord], 0, "duplicate ordinal for terrain '{}'", terrain.as_str());
        let idx = TERRAIN_VOCAB.encode(terrain.as_str());
        assert!(idx > 0, "terrain '{}' missing from TERRAIN_VOCAB", terrain.as_str());
        table[ord] = idx;
    }
    table
});

/// Encode a `Terrain` in O(1) via an exhaustive-match ordinal table aligned with `TERRAIN_VOCAB`.
pub fn encode_terrain(terrain: Terrain) -> u16 {
    TERRAIN_INDEX_TABLE[terrain_ordinal(terrain)]
}

const fn site_type_ordinal(site_type: SiteType) -> usize {
    match site_type {
        SiteType::Village => 0,
        SiteType::Monastery => 1,
        SiteType::MagicalGlade => 2,
        SiteType::Keep => 3,
        SiteType::MageTower => 4,
        SiteType::AncientRuins => 5,
        SiteType::Dungeon => 6,
        SiteType::Tomb => 7,
        SiteType::MonsterDen => 8,
        SiteType::SpawningGrounds => 9,
        SiteType::Mine => 10,
        SiteType::DeepMine => 11,
        SiteType::Portal => 12,
        SiteType::City => 13,
        SiteType::Maze => 14,
        SiteType::Labyrinth => 15,
        SiteType::RefugeeCamp => 16,
        SiteType::VolkaresCamp => 17,
        SiteType::HiddenValley => 18,
        SiteType::Necropolis => 19,
        SiteType::Graveyard => 20,
    }
}

static SITE_INDEX_TABLE: LazyLock<[u16; ALL_SITE_TYPES.len()]> = LazyLock::new(|| {
    let mut table = [0u16; ALL_SITE_TYPES.len()];
    for site_type in ALL_SITE_TYPES {
        let ord = site_type_ordinal(site_type);
        assert_eq!(table[ord], 0, "duplicate ordinal for site '{}'", site_type.as_str());
        let idx = SITE_VOCAB.encode(site_type.as_str());
        assert!(idx > 0, "site '{}' missing from SITE_VOCAB", site_type.as_str());
        table[ord] = idx;
    }
    table
});

/// Encode a `SiteType` in O(1) via an exhaustive-match ordinal table aligned with `SITE_VOCAB`.
pub fn encode_site_type(site_type: SiteType) -> u16 {
    SITE_INDEX_TABLE[site_type_ordinal(site_type)]
}

// =============================================================================
// Encoder-internal vocabularies (single list, sorted lazily)
// =============================================================================

define_vocab!(ACTION_TYPE_VOCAB, ACTION_TYPE_VOCAB_NAME, [
    ACTION_ACTIVATE_MAGICAL_GLADE,
    "ACTIVATE_TACTIC", "ACTIVATE_UNIT",
    ACTION_ABANDON_MAZE_ENTRY,
    ACTION_ADD_RAMPAGING_HEX,
    "ALTAR_TRIBUTE",
    "ANNOUNCE_END_OF_ROUND", "APPLY_BLOCK_BOOST",
    "ASSIGN_BANNER", "ASSIGN_DAMAGE",
    "BEGIN_INTERACTION", "BEGIN_PEACEFUL_MOMENT_HEALING",
    "BURN_MONASTERY", "BUY_SPELL",
    "CANCEL_COOPERATIVE_PROPOSAL", "CHALLENGE_RAMPAGING",
    "CHOOSE_LEVEL_UP_AA", "CHOOSE_LEVEL_UP_SKILL", ACTION_CHOOSE_PVP_ATTENDANCE, "COMPLETE_REST",
    ACTION_CONFIRM_RAMPAGING_CHALLENGE,
    "CONVERT_INFLUENCE_TO_BLOCK", "CONVERT_MOVE_TO_ATTACK",
    "DECLARE_ATTACK_TARGETS", "DECLARE_BLOCK", "DECLARE_REST",
    "DISBAND_UNIT_FOR_REWARD", "DISCARD_FACTION_TOKEN_FOR_BONUS",
    "END_COMBAT_PHASE", ACTION_END_MOVEMENT, "END_TURN",
    "ENTER_SITE", "EXPLORE",
    ACTION_ENTER_MAZE_PATH,
    ACTION_FLIP_SKILL_BACK,
    ACTION_FORCE_PVP_RETREAT,
    "FORFEIT_TURN", "FORFEIT_UNIT_REWARD",
    ACTION_INITIATE_PVP,
    "INTERACT",
    "LEARN_ADVANCED_ACTION", "MOVE",
    "PAY_HEROES_ASSAULT_INFLUENCE", "PAY_THUGS_DAMAGE_INFLUENCE",
    ACTION_PERFORM_INCANTATION,
    ACTION_SEAL_GRAVEYARD,
    "DECLINE_PLUNDER",
    "PLAY_CARD", "PLAY_CARD_SIDEWAYS", "PLUNDER_VILLAGE",
    ACTION_STEAL_PVP_ARTIFACT,
    "PROPOSE_COOPERATIVE_ASSAULT", "RECRUIT_UNIT",
    ACTION_CANCEL_VOLKARE_COOP,
    ACTION_DECLINE_VOLKARE_COOP_DEFENSE,
    ACTION_PROPOSE_VOLKARE_COOP,
    ACTION_RESPOND_TO_VOLKARE_COOP,
    ACTION_REMOVE_MAGICAL_SEAL,
    "REROLL_SOURCE_DICE",
    "RESOLVE_ATTACK",
    "RESOLVE_BANNER_PROTECTION",
    "RESOLVE_BOOK_OF_WISDOM", "RESOLVE_CHOICE",
    "RESOLVE_CRYSTAL_ROLL_COLOR",
    "RESOLVE_DECOMPOSE",
    "RESOLVE_DISCARD_FOR_BONUS",
    "RESOLVE_GLADE_WOUND",
    ACTION_RESOLVE_PITY_WOUND,
    ACTION_PICK_AUCTION_HERO, ACTION_BID_HERO_AUCTION, ACTION_PASS_HERO_AUCTION,
    "RESOLVE_HEX_COST_REDUCTION", "RESOLVE_MAXIMAL_EFFECT",
    "RESOLVE_MEDITATION", "RESOLVE_SOURCE_OPENING_REROLL",
    "RESOLVE_CARD_END_TURN_EFFECT", "RESOLVE_TACTIC_DECISION",
    "RESOLVE_TERRAIN_COST_REDUCTION", "RESOLVE_TRAINING",
    "RESOLVE_UNIT_MAINTENANCE", ACTION_RESOLVE_ACTION_UPGRADES, ACTION_RESOLVE_CONTROL_OVER_OFFERS, ACTION_RESOLVE_DRAFTED_AA_INSERT, ACTION_RESOLVE_GHOSTLY_ATTACK, ACTION_RESOLVE_HIGHER_LEVEL_DRAFT, ACTION_RESOLVE_INITIAL_AA_DRAFT, ACTION_RESOLVE_PURSUIT_MOVE, ACTION_RESOLVE_VOLKARE_ATTACK,
    "RESPOND_TO_COOPERATIVE_PROPOSAL",
    "RETURN_INTERACTIVE_SKILL",
    ACTION_ROTATE_MASTER_OF_CHAOS_FREE,
    ACTION_SELECT_SECRET_SITE_HEX,
    ACTION_SELECT_INTERACTIVE_COMBAT_COLOR,
    ACTION_UNDERGROUND_TRAVEL,
    "SELECT_ARTIFACT", "SELECT_REWARD", "SELECT_TACTIC",
    ACTION_SKIP_FREE_EXPLORE,
    ACTION_SPEND_HEALING_ON_HERO,
    ACTION_SPEND_HEALING_ON_UNIT,
    "SPEND_MOVE_ON_CUMBERSOME",
    "UNDO", "USE_BANNER_FEAR", "USE_FACTION_TOKEN", "USE_SKILL",
    "ADD_ELITE_TO_OFFER", ACTION_ADD_REGULAR_UNIT_TO_OFFER, "BUY_ARTIFACT",
    ACTION_PURSUE_STRAGGLERS,
    "BUY_CITY_ADVANCED_ACTION", "BUY_CITY_ADVANCED_ACTION_FROM_DECK",
    "RESOLVE_CIRCLET_OF_PROFICIENCY", "RESOLVE_TOME_OF_ALL_SPELLS",
    "USE_BANNER_COURAGE",
]);

define_vocab!(MODE_VOCAB, MODE_VOCAB_NAME, [
    "combat", MODE_INTERACTIVE_COMBAT_SELECTION, "normal_turn",
    "pending_artifact_selection",
    "pending_banner_protection",
    "pending_book_of_wisdom", "pending_choice",
    "pending_crystal_joy_reclaim", "pending_crystal_roll",
    "pending_decompose",
    "pending_deep_mine",
    "pending_discard_for_bonus",
    MODE_PENDING_FREE_EXPLORE,
    "pending_glade_wound",
    MODE_PENDING_PITY_WOUND,
    MODE_HERO_AUCTION,
    "pending_hex_cost_reduction", "pending_level_up",
    "pending_maximal_effect", "pending_meditation",
    "pending_plunder_decision",
    MODE_PENDING_ACTION_UPGRADES,
    MODE_PENDING_CONTROL_OVER_OFFERS,
    MODE_PENDING_DRAFTED_AA_INSERT,
    MODE_PENDING_HIGHER_LEVEL_DRAFT,
    MODE_PENDING_INITIAL_AA_DRAFT,
    MODE_PENDING_PURSUIT_MOVE_CHOICE,
    MODE_PENDING_RAMPAGING_CHALLENGE,
    MODE_PENDING_SELECT_SECRET_SITE_HEX,
    "pending_reward",
    "pending_source_opening_reroll", "pending_steady_tempo",
    "pending_tactic_decision", "pending_terrain_cost_reduction",
    "pending_training", "pending_unit_maintenance", MODE_PENDING_GHOSTLY_ATTACK, MODE_PENDING_VOLKARE_ATTACK,
    MODE_PENDING_VOLKARE_COOP,
    MODE_PVP_DEFENDER_ATTENDANCE,
    "tactics_selection",
]);

define_vocab!(SOURCE_VOCAB, SOURCE_VOCAB_NAME, [
    SOURCE_ACTION_UPGRADES_PICK_AA,
    SOURCE_ACTION_UPGRADES_SKIP,
    SOURCE_ACTION_UPGRADES_THROW_AWAY,
    "banner_protection.remove", "banner_protection.skip",
    "book_of_wisdom.card",
    "card_end_turn.accept", "card_end_turn.select_discard", "card_end_turn.skip",
    "circlet_of_proficiency.card",
    "combat.apply_block_boost",
    "combat.assign_damage", "combat.banner_fear",
    "combat.convert_influence_to_block", "combat.convert_move_to_attack",
    "combat.cumbersome", "combat.declare_block",
    "combat.declare_targets",
    "combat.end_phase",
    "combat.faction_tokens.activate",
    "combat.heroes_assault_payment",
    SOURCE_COMBAT_INTERACTIVE_SELECT_COLOR,
    "combat.play_card.basic", "combat.play_card.powered",
    "combat.play_card.sideways.move", "combat.play_card.sideways.influence",
    "combat.play_card.sideways.attack", "combat.play_card.sideways.block",
    "combat.resolve_attack",
    SOURCE_COMBAT_REMOVE_MAGICAL_SEAL,
    "combat.skills.activate", SOURCE_COMBAT_FLIP_SKILL_BACK, "combat.units.activate",
    "combat.thugs_payment",
    "combat.use_banner_courage",
    "cooperative.cancel", "cooperative.propose", "cooperative.respond",
    SOURCE_VOLKARE_COOP_CANCEL,
    SOURCE_VOLKARE_COOP_DECLINE_DEFENSE,
    SOURCE_VOLKARE_COOP_PROPOSE,
    SOURCE_VOLKARE_COOP_RESPOND,
    "crystal_roll.color",
    "decompose.card",
    "discard_for_bonus.choice",
    SOURCE_DRAFTED_AA_INSERT_CARD,
    SOURCE_FREE_EXPLORE_SKIP,
    SOURCE_GHOSTLY_ATTACK_FULL_TURN,
    SOURCE_GHOSTLY_ATTACK_LIMITED,
    "glade.discard", "glade.hand", "glade.skip",
    SOURCE_INITIAL_AA_DRAFT_CARD,
    SOURCE_PITY_WOUND_REMOVE, SOURCE_PITY_WOUND_SKIP,
    SOURCE_HERO_AUCTION_PICK, SOURCE_HERO_AUCTION_BID, SOURCE_HERO_AUCTION_PASS,
    "hex_cost_reduction.coordinate",
    SOURCE_HIGHER_LEVEL_DRAFT_BUY_AA,
    SOURCE_HIGHER_LEVEL_DRAFT_BUY_ARTIFACT,
    SOURCE_HIGHER_LEVEL_DRAFT_BUY_CRYSTAL,
    SOURCE_HIGHER_LEVEL_DRAFT_BUY_SPELL,
    SOURCE_HIGHER_LEVEL_DRAFT_BUY_UNIT,
    SOURCE_HIGHER_LEVEL_DRAFT_CLAIM_AA,
    SOURCE_HIGHER_LEVEL_DRAFT_FINISH,
    "level_up.aa", "level_up.common", "level_up.drawn",
    "maximal_effect.card",
    "meditation.done",
    "meditation.place.bottom", "meditation.place.top", "meditation.select",
    "normal.assign_banner",
    "normal.challenge", SOURCE_NORMAL_END_MOVEMENT, "normal.explore",
    "normal.faction_tokens.activate",
    "normal.faction_tokens.discard_fame",
    "normal.faction_tokens.discard_influence",
    "normal.move",
    SOURCE_NORMAL_REMOVE_MAGICAL_SEAL,
    "normal.play_card.basic", "normal.play_card.powered",
    "normal.play_card.sideways.move", "normal.play_card.sideways.influence",
    "normal.play_card.sideways.attack", "normal.play_card.sideways.block",
    "normal.begin_peaceful_moment_healing",
    SOURCE_NORMAL_HEALING_POOL_HERO,
    SOURCE_NORMAL_HEALING_POOL_UNIT,
    "normal.site.add_elite_to_offer", SOURCE_ADD_REGULAR_UNIT_TO_OFFER, "normal.site.altar_tribute",
    SOURCE_PURSUE_STRAGGLERS,
    "normal.site.begin_interaction",
    "normal.site.burn_monastery", "normal.site.buy_aa",
    "normal.site.buy_artifact", "normal.site.buy_city_aa",
    "normal.site.buy_city_aa_deck",
    "normal.site.buy_spell", "normal.site.enter",
    "normal.site.interact",
    SOURCE_MAZE_ABANDON, SOURCE_MAZE_PATH,
    SOURCE_ACTIVATE_MAGICAL_GLADE, SOURCE_PERFORM_INCANTATION, SOURCE_SEAL_GRAVEYARD,
    "normal.skills.activate", SOURCE_NORMAL_FLIP_SKILL_BACK, "normal.skills.return",
    SOURCE_ROTATE_MASTER_OF_CHAOS_FREE,
    "normal.tactic.activate",
    "normal.tactic.reroll",
    "normal.turn.announce_end_round", "normal.turn.complete_rest",
    "normal.turn.declare_rest", "normal.turn.end_turn", "normal.turn.forfeit",
    "normal.units.activate", "normal.units.recruit",
    "pending.select_artifact",
    "plunder_decision.decline", "plunder_decision.plunder",
    "pending_choice.index",
    "pending_choice.gain_move", "pending_choice.gain_attack",
    "pending_choice.gain_block", "pending_choice.gain_healing",
    "pending_choice.gain_influence", "pending_choice.gain_mana",
    "pending_choice.draw_cards", "pending_choice.gain_fame",
    "pending_choice.gain_crystal", "pending_choice.apply_modifier",
    "pending_choice.change_reputation", "pending_choice.noop",
    "pending_choice.card_boost", "pending_choice.ready_unit",
    "pending_choice.compound", "pending_choice.conditional",
    "pending_choice.scaling",
    "pending_choice.scout_peek_hex", "pending_choice.scout_peek_pile",
    "pending_reward.card",
    SOURCE_CONTROL_OVER_OFFERS_RESOLVE,
    SOURCE_NORMAL_UNDERGROUND_TRAVEL,
    SOURCE_PURSUIT_MOVE_CHOICE,
    SOURCE_RAMPAGING_CHALLENGE_ADD, SOURCE_RAMPAGING_CHALLENGE_CONFIRM,
    SOURCE_SECRET_SITE_HEX_CHOICE,
    "source_opening.keep", "source_opening.reroll",
    "pending_tactic_decision.card", "pending_tactic_decision.cards.0",
    "pending_tactic_decision.cards.1", "pending_tactic_decision.cards.2",
    "pending_tactic_decision.cards.3",
    "pending_tactic_decision.die",
    "pending_tactic_decision.sparing.stash", "pending_tactic_decision.sparing.take",
    "tactics.available",
    "terrain_cost_reduction.terrain",
    "tome_of_all_spells.card",
    "training.card",
    "turn.end_turn", "turn.undo",
    "unit_maintenance.disband", "unit_maintenance.keep",
    "unit_reward.disband", "unit_reward.forfeit",
    SOURCE_VOLKARE_FLEE, SOURCE_VOLKARE_FULL_TURN, SOURCE_VOLKARE_LIMITED,
    SOURCE_NORMAL_PVP_INITIATE,
    SOURCE_PVP_ATTENDANCE_FULL,
    SOURCE_PVP_ATTENDANCE_PARTIAL,
    SOURCE_PVP_MELEE_FORCE_RETREAT,
    SOURCE_PVP_MELEE_STEAL_DISCARD,
    SOURCE_PVP_MELEE_STEAL_PLAY_AREA,
    SOURCE_PVP_MELEE_STEAL_WOUNDED_UNIT,
    "pending_choice.add_siege_to_attacks",
    "pending_choice.gain_coldfire_attack",
    "pending_choice.gain_coldfire_block",
    "pending_choice.gain_mana_token",
    "pending_choice.transform_attacks_coldfire",
]);

// =============================================================================
// Tests
// =============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    const ALL_VOCABS: [&Vocabulary; 9] = [
        &CARD_VOCAB,
        &UNIT_VOCAB,
        &ENEMY_VOCAB,
        &ACTION_TYPE_VOCAB,
        &MODE_VOCAB,
        &SOURCE_VOCAB,
        &SITE_VOCAB,
        &TERRAIN_VOCAB,
        &SKILL_VOCAB,
    ];

    fn fnv1a_64_vocab(values: &[&str]) -> u64 {
        let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
        for value in values {
            for byte in value.as_bytes() {
                hash ^= u64::from(*byte);
                hash = hash.wrapping_mul(0x0100_0000_01b3);
            }
            hash ^= 0;
            hash = hash.wrapping_mul(0x0100_0000_01b3);
        }
        hash
    }

    #[test]
    fn golden_vocab_fingerprints_match_v31() {
        assert_eq!(FEATURE_VOCABULARY_VERSION, 31);
        let expected: [(&str, usize, u64); 9] = [
            (CARD_VOCAB_NAME, 135, 0xdd0b_4247_1945_7df2),
            (UNIT_VOCAB_NAME, 32, 0x09d1_66a0_17bd_1d3c),
            (ENEMY_VOCAB_NAME, 75, 0x9130_b1fd_1eb6_1dc1),
            (ACTION_TYPE_VOCAB_NAME, 115, 0xf3bf_6493_4810_e682),
            (MODE_VOCAB_NAME, 42, 0xa61e_5ce8_d0f6_c348),
            (SOURCE_VOCAB_NAME, 189, 0xf221_7c61_fc6e_42ec),
            (SITE_VOCAB_NAME, 22, 0x106b_dd49_ab65_b845),
            (TERRAIN_VOCAB_NAME, 10, 0x592f_e2aa_6ec2_72d7),
            (SKILL_VOCAB_NAME, 71, 0x45f7_11fb_c266_1cbd),
        ];
        for (vocab, (expected_name, expected_size, expected_hash)) in
            ALL_VOCABS.into_iter().zip(expected)
        {
            assert_eq!(vocab.name, expected_name);
            let actual_size = vocab.size();
            let actual_hash = fnv1a_64_vocab(vocab.values());
            assert_eq!(
                (actual_size, actual_hash),
                (expected_size, expected_hash),
                "{}: mismatch (actual size={actual_size}, hash={actual_hash:#018x})",
                vocab.name,
            );
        }
    }

    #[test]
    fn all_vocabs_are_strictly_sorted_and_unique() {
        for vocab in ALL_VOCABS {
            for window in vocab.values().windows(2) {
                assert!(
                    window[0] < window[1],
                    "{}: '{}' >= '{}' — entries not strictly sorted/unique",
                    vocab.name,
                    window[0],
                    window[1],
                );
            }
        }
    }

    #[test]
    #[should_panic(expected = "contains duplicate entry 'dup'")]
    fn build_sorted_unique_panics_on_duplicates() {
        let _ = build_sorted_unique("test_vocab", vec!["beta", "dup", "alpha", "dup"]);
    }

    #[test]
    fn encode_terrain_matches_vocab_lookup_for_all_variants() {
        for terrain in ALL_TERRAINS {
            let direct = encode_terrain(terrain);
            let via_vocab = TERRAIN_VOCAB.encode(terrain.as_str());
            assert!(direct > 0, "terrain '{}' encoded to UNK", terrain.as_str());
            assert_eq!(direct, via_vocab, "mismatch for terrain '{}'", terrain.as_str());
        }
    }

    #[test]
    fn encode_site_type_matches_vocab_lookup_for_all_variants() {
        for site_type in ALL_SITE_TYPES {
            let direct = encode_site_type(site_type);
            let via_vocab = SITE_VOCAB.encode(site_type.as_str());
            assert!(direct > 0, "site '{}' encoded to UNK", site_type.as_str());
            assert_eq!(direct, via_vocab, "mismatch for site '{}'", site_type.as_str());
        }
    }

    #[test]
    fn retired_legacy_entries_are_removed() {
        const RETIRED_ACTION_TYPES: &[&str] = &[
            "ASSIGN_ATTACK",
            "ASSIGN_BLOCK",
            "DEBUG_ADD_FAME",
            "DEBUG_TRIGGER_LEVEL_UP",
            "DECLARE_ATTACK",
            "DECLARE_BLOCK_TARGET",
            "DISBAND_UNIT",
            "ENTER_COMBAT",
            "FINALIZE_ATTACK",
            "FINALIZE_BLOCK",
            "LEARN_ADVANCED",
            "RESOLVE_CRYSTAL_JOY_RECLAIM",
            "RESOLVE_DEEP_MINE",
            "RESOLVE_DISCARD",
            "RESOLVE_DISCARD_FOR_CRYSTAL",
            "REST",
            "UNASSIGN_ATTACK",
            "UNASSIGN_BLOCK",
        ];
        const RETIRED_SOURCES: &[&str] = &[
            "artifact_crystal_color",
            "artifact_selection.card",
            "combat.assign_attack",
            "combat.assign_block",
            "combat.declare_block_target",
            "combat.finalize_attack",
            "combat.finalize_block",
            "combat.play_card.sideways",
            "crystal_joy.card",
            "crystal_joy.skip",
            "deep_mine.color",
            "discard_cost.optional_skip",
            "discard_cost.required",
            "discard_for_attack.none",
            "discard_for_attack.one",
            "discard_for_crystal.card",
            "discard_for_crystal.skip",
            "normal.banners.assign",
            "normal.learning_aa",
            "normal.play_card.sideways",
            "normal.site.heal",
            "normal.tactic.pending",
            "normal.units.recruit.disband",
            "pending_reward.auto",
            "pending_reward.unit",
            "pending_reward.unit.disband",
            "steady_tempo.place",
            "steady_tempo.skip",
        ];
        const RETIRED_MODES: &[&str] = &[
            "cannot_act",
            "pending_discard_cost",
            "pending_discard_for_crystal",
        ];

        assert_eq!(FEATURE_VOCABULARY_VERSION, 31);
        for &entry in RETIRED_ACTION_TYPES {
            assert_eq!(ACTION_TYPE_VOCAB.encode(entry), 0, "retired action type '{entry}' still present");
        }
        for &entry in RETIRED_SOURCES {
            assert_eq!(SOURCE_VOCAB.encode(entry), 0, "retired source '{entry}' still present");
        }
        for &entry in RETIRED_MODES {
            assert_eq!(MODE_VOCAB.encode(entry), 0, "retired mode '{entry}' still present");
        }
    }

    #[test]
    fn encode_known_entries_and_unknown_returns_zero() {
        assert!(CARD_VOCAB.encode(mk_data::cards::CARD_MARCH) > 0);
        assert!(CARD_VOCAB.contains(mk_data::cards::CARD_WOUND));
        assert!(!CARD_VOCAB.contains("fake_card"));
        assert!(UNIT_VOCAB.encode(mk_data::units::UNIT_PEASANTS) > 0);
        assert!(ENEMY_VOCAB.encode(mk_data::enemies::ENEMY_FIRE_DRAGON) > 0);
        assert!(ACTION_TYPE_VOCAB.encode(ACTION_FLIP_SKILL_BACK) > 0);
        assert!(MODE_VOCAB.encode(MODE_PENDING_VOLKARE_ATTACK) > 0);
        assert!(SOURCE_VOCAB.encode(SOURCE_NORMAL_FLIP_SKILL_BACK) > 0);
        assert!(SITE_VOCAB.encode(SiteType::Village.as_str()) > 0);
        assert!(TERRAIN_VOCAB.encode(Terrain::Plains.as_str()) > 0);
        assert!(SKILL_VOCAB.encode(mk_data::skills::SKILL_ARYTHEA_DARK_PATHS) > 0);
        assert_eq!(CARD_VOCAB.encode("nonexistent_card"), 0);
        assert_eq!(UNIT_VOCAB.encode(""), 0);
        assert_eq!(ENEMY_VOCAB.encode("unknown_enemy"), 0);
    }

    #[test]
    fn decode_round_trips_with_encode_for_all_vocabs() {
        for vocab in ALL_VOCABS {
            assert_eq!(vocab.decode(0), None, "{}: index 0 should decode to None", vocab.name);
            assert_eq!(
                vocab.decode(vocab.size() as u16),
                None,
                "{}: out-of-range index should decode to None",
                vocab.name,
            );
            for &entry in vocab.values() {
                let idx = vocab.encode(entry);
                assert!(idx > 0, "{}: '{}' encoded to UNK", vocab.name, entry);
                assert_eq!(
                    vocab.decode(idx),
                    Some(entry),
                    "{}: decode(encode('{}')) mismatch",
                    vocab.name,
                    entry,
                );
            }
        }
    }
}
