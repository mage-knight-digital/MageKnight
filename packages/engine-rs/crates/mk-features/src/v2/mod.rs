//! RL Observation Encoder v2 — pre-unified flat entity sequence and player-centric
//! hidden-information-safe state representation.

pub mod state_encoder;
pub mod static_stats;
pub mod types;

#[cfg(test)]
mod tests;

pub use state_encoder::encode_state_v2;
pub use types::{
    encode_hero, EntityIndexMap, EntityTokenV2, EntityType, OfferKind, StateFeaturesV2,
    ENTITY_SCALAR_DIM_V2, NUM_ENTITY_TYPES_V2, NUM_POOLS_V2, STATE_SCALAR_DIM_V2,
};
