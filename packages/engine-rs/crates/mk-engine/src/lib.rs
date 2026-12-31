//! Game logic for Mage Knight — validate, execute, effects, legal actions.
//!
//! All mutable game logic lives here. No Python dependency.
//! Action dispatch depends on effect, skill, card-play, and other game modules,
//! which use the game data and types. The effect queue never imports the action pipeline.

pub mod action_pipeline;
pub mod action_upgrades;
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
pub mod determinize;
pub mod draft_at_start;
pub mod dummy_player;
pub mod dungeon_lords;
pub mod effect_queue;
pub mod end_turn;
pub mod example_map;
pub mod faction_scenarios;
pub mod faction_tokens;
pub mod fame;
pub mod ghostly_attacks;
pub mod hero_auction;
pub mod higher_level_draft;
pub mod legal_actions;
pub mod liberation;
pub mod mana;
pub mod modifiers;
pub mod movement;
pub mod pursuit;
pub mod pvp;
mod public_choice_event;
pub mod scoring;
mod select_enemy;
pub(crate) mod site_entry;
mod skills;
pub mod setup;
pub mod state_key;
pub mod teams;
pub mod undo;
mod unit_abilities;
mod unit_eligibility;
pub mod volkare;
pub mod volkare_army;
pub mod volkare_coop;

#[cfg(test)]
mod megapolis_tests;

#[cfg(test)]
pub(crate) fn make_unit(
    instance_id: &str,
    unit_id: &str,
    level: u8,
    wounded: bool,
) -> mk_types::state::PlayerUnit {
    mk_types::state::PlayerUnit {
        instance_id: mk_types::ids::UnitInstanceId::from(instance_id),
        unit_id: mk_types::ids::UnitId::from(unit_id),
        level,
        state: mk_types::enums::UnitState::Ready,
        wounded,
        poisoned: false,
        used_resistance_this_combat: false,
        used_ability_indices: Vec::new(),
        mana_token: None,
    }
}
