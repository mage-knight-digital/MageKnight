//! RL feature extraction — state/action encoding for Mage Knight.
//!
//! Produces identical output to the Python encoder for checkpoint compatibility.
//!
//! # Architecture
//!
//! ```text
//! encode_step(state, player_idx, action_set)
//!   ├── encode_state()   → StateFeatures (99 scalars + entity pools)
//!   ├── derive_mode()    → mode_id
//!   ├── encode_actions() → Vec<ActionFeatures> (6 IDs + 34 scalars each)
//!   │     └── derive_source() per action
//!   └── EncodedStep { state, actions }
//! ```

pub mod action_encoder;
pub(crate) mod headline;
pub mod mode_derivation;
pub mod source_derivation;
pub mod state_encoder;
pub mod types;
pub mod v2;
pub mod vocab;

pub use types::{
    ActionFeatures, EncodedStep, StateFeatures, ACTION_ID_COUNT, ACTION_SCALAR_DIM,
    COMBAT_ENEMY_SCALAR_DIM, HEX_SCALAR_DIM, MAP_ENEMY_SCALAR_DIM, SITE_SCALAR_DIM,
    STATE_ID_COUNT, STATE_SCALAR_DIM, UNIT_SCALAR_DIM,
};
pub use v2::{
    encode_actions_v2, encode_state_v2, encode_step_v2, resolve_action_entity_pointers,
    ActionEntityPointers, ActionFeaturesV2, EncodedStepV2, EntityIndexMap, EntityTokenV2,
    EntityType, OfferKind, StateFeaturesV2, ENTITY_ID_COUNT_V2, ENTITY_SCALAR_DIM_V2,
    NUM_ENTITY_TYPES_V2, NUM_POOLS_V2, STATE_ID_COUNT_V2, STATE_SCALAR_DIM_V2,
};
pub use vocab::{
    ACTION_TYPE_VOCAB, CARD_VOCAB, ENEMY_VOCAB, FEATURE_VOCABULARY_VERSION, MODE_VOCAB, SITE_VOCAB,
    SKILL_VOCAB, SOURCE_VOCAB, TERRAIN_VOCAB, UNIT_VOCAB,
};

/// Monotonic version of the RL feature encoding semantics.
///
/// - v1: legacy encoding (revealed map enemies accidentally encoded suffixed token_ids as `<UNK>`)
/// - v2: revealed map enemies strip token suffix via `enemy_id_from_token` (#1211)
/// - v3: exhaustive choice enrichment via shared choice descriptors (Done/Skip flags,
///   MysteriousBox, PeacefulMoment/PuppetMaster/CurseAttackIndex IDs, DeepMine,
///   SelectCombatEnemy, and UnitAbilityChoice including Altem Mages mana costs) (#1233)
/// - v4: Magic Talent offer-spell Basic/Powered mode flags (`SLOT_IS_BASIC`/`SLOT_IS_POWERED`)
///   and colored-card discard choice encoding (#1315)
/// - v5: delegate combat attack/block progress to `mk_engine::combat_resolution`,
///   exclude defeated/hidden enemies from combat totals, rescale Fame `/ 100.0`,
///   deduplicate rampaging map enemies, and eliminate action-encoding collisions
///   across combat/unit/explore/subset/commerce/catch-all variants (#1671)
/// - v6: unpack `CardEffect::Compound` in `enrich_choice_effect_scalars` while preserving
///   the first non-zero `SLOT_AMOUNT` so Horn of Wrath powered options and Mysterious Box
///   choices expose inner attack/block/mana scalars (#1771)
pub const FEATURE_ENCODING_VERSION: u32 = 6;

/// Encoding version for the additive v2 observation representation (#1673).
///
/// - v6: initial v2 encoder layout (#1673, #1674)
/// - v7: unpack `CardEffect::Compound` in shared choice action scalar enrichment (#1771)
pub const FEATURE_ENCODING_VERSION_V2: u32 = 7;

use mk_types::legal_action::LegalActionSet;
use mk_types::state::GameState;

/// Encode one decision step: state features + per-action features.
///
/// This is the main entry point for the RL feature encoding pipeline.
pub fn encode_step(
    state: &GameState,
    player_idx: usize,
    action_set: &LegalActionSet,
) -> EncodedStep {
    let state_features = state_encoder::encode_state(state, player_idx);
    let action_features =
        action_encoder::encode_actions(state, player_idx, &action_set.actions);

    EncodedStep {
        state: state_features,
        actions: action_features,
    }
}
