//! Game logic for Mage Knight — validate, execute, effects, legal actions.
//!
//! All mutable game logic lives here. No Python dependency.
//! Action dispatch depends on effect, skill, card-play, and other game modules,
//! which use the game data and types. The effect queue never imports the action pipeline.

pub mod action_pipeline;
mod action_result;
mod card_payment;
pub mod card_play;
pub mod client_state;
pub mod choice_description;
pub mod choice_identity;
pub mod combat;
pub mod combat_search;
pub mod combat_resolution;
pub(crate) mod commerce;
pub mod commerce_search;
pub mod cooperative_assault;
pub mod dummy_player;
pub mod effect_queue;
pub mod end_turn;
pub mod example_map;
pub mod legal_actions;
pub mod mana;
pub mod modifiers;
pub mod movement;
mod public_choice_event;
pub mod scoring;
mod select_enemy;
mod skills;
pub mod setup;
pub mod undo;
mod unit_eligibility;
