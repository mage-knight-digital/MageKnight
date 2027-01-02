//! Source derivation — maps LegalAction variant + game context to a source string.
//!
//! The source string tells the network where in the action tree this action
//! comes from (e.g., "normal.move", "combat.play_card.basic", "pending_choice.gain_attack").

use mk_types::effect::CardEffect;
use mk_types::enums::{FactionTokenDiscardBonus, SidewaysAs};
use mk_types::legal_action::{GhostlyAttackDecision, LegalAction, VolkareAttackDecision};
use mk_types::pending::{ActivePending, PendingTacticDecision};
use mk_types::state::GameState;

use crate::vocab::{
    SOURCE_ACTIVATE_MAGICAL_GLADE, SOURCE_COMBAT_FLIP_SKILL_BACK,
    SOURCE_CONTROL_OVER_OFFERS_RESOLVE, SOURCE_DRAFTED_AA_INSERT_CARD,
    SOURCE_FREE_EXPLORE_SKIP, SOURCE_GHOSTLY_ATTACK_FULL_TURN, SOURCE_GHOSTLY_ATTACK_LIMITED,
    SOURCE_INITIAL_AA_DRAFT_CARD, SOURCE_MAZE_ABANDON, SOURCE_MAZE_PATH,
    SOURCE_NORMAL_END_MOVEMENT, SOURCE_NORMAL_FLIP_SKILL_BACK, SOURCE_NORMAL_PVP_INITIATE,
    SOURCE_PERFORM_INCANTATION, SOURCE_PURSUIT_MOVE_CHOICE, SOURCE_PVP_ATTENDANCE_FULL,
    SOURCE_PVP_ATTENDANCE_PARTIAL, SOURCE_RAMPAGING_CHALLENGE_ADD,
    SOURCE_RAMPAGING_CHALLENGE_CONFIRM, SOURCE_ROTATE_MASTER_OF_CHAOS_FREE,
    SOURCE_SEAL_GRAVEYARD, SOURCE_VOCAB, SOURCE_VOLKARE_COOP_CANCEL,
    SOURCE_VOLKARE_COOP_DECLINE_DEFENSE, SOURCE_VOLKARE_COOP_PROPOSE,
    SOURCE_VOLKARE_COOP_RESPOND, SOURCE_VOLKARE_FLEE, SOURCE_VOLKARE_FULL_TURN,
    SOURCE_VOLKARE_LIMITED,
};

/// Derive the source string for a legal action and return its SOURCE_VOCAB index.
pub fn derive_source(action: &LegalAction, state: &GameState, player_idx: usize) -> u16 {
    let source_str = derive_source_str(action, state, player_idx);
    SOURCE_VOCAB.encode(source_str)
}

/// Derive the source string for a legal action.
pub fn derive_source_str(action: &LegalAction, state: &GameState, player_idx: usize) -> &'static str {
    let in_combat = mk_engine::pvp::is_in_any_combat(state);

    match action {
        // === Movement & Exploration ===
        LegalAction::Move { .. } => "normal.move",
        LegalAction::UndergroundTravel { .. } => crate::vocab::SOURCE_NORMAL_UNDERGROUND_TRAVEL,
        LegalAction::SelectSecretSiteHex { .. } => crate::vocab::SOURCE_SECRET_SITE_HEX_CHOICE,
        LegalAction::Explore { .. } => "normal.explore",
        LegalAction::ChallengeRampaging { .. } => "normal.challenge",
        LegalAction::EndMovement => SOURCE_NORMAL_END_MOVEMENT,
        LegalAction::ResolvePursuitMove { .. } => SOURCE_PURSUIT_MOVE_CHOICE,
        LegalAction::ResolveControlOverOffers { .. } => SOURCE_CONTROL_OVER_OFFERS_RESOLVE,
        LegalAction::ResolveHigherLevelDraft { action } => match action {
            mk_types::legal_action::HigherLevelDraftAction::ClaimFreeAdvancedAction { .. } => {
                crate::vocab::SOURCE_HIGHER_LEVEL_DRAFT_CLAIM_AA
            }
            mk_types::legal_action::HigherLevelDraftAction::BuyAdvancedAction { .. } => {
                crate::vocab::SOURCE_HIGHER_LEVEL_DRAFT_BUY_AA
            }
            mk_types::legal_action::HigherLevelDraftAction::BuyUnit { .. } => {
                crate::vocab::SOURCE_HIGHER_LEVEL_DRAFT_BUY_UNIT
            }
            mk_types::legal_action::HigherLevelDraftAction::BuySpell { .. } => {
                crate::vocab::SOURCE_HIGHER_LEVEL_DRAFT_BUY_SPELL
            }
            mk_types::legal_action::HigherLevelDraftAction::BuyArtifact { .. } => {
                crate::vocab::SOURCE_HIGHER_LEVEL_DRAFT_BUY_ARTIFACT
            }
            mk_types::legal_action::HigherLevelDraftAction::BuyCrystal { .. } => {
                crate::vocab::SOURCE_HIGHER_LEVEL_DRAFT_BUY_CRYSTAL
            }
            mk_types::legal_action::HigherLevelDraftAction::Finish => {
                crate::vocab::SOURCE_HIGHER_LEVEL_DRAFT_FINISH
            }
        },
        LegalAction::ResolveActionUpgrades { action } => match action {
            mk_types::legal_action::ActionUpgradesAction::PickAdvancedAction { .. } => {
                crate::vocab::SOURCE_ACTION_UPGRADES_PICK_AA
            }
            mk_types::legal_action::ActionUpgradesAction::ThrowAwayCard { .. } => {
                crate::vocab::SOURCE_ACTION_UPGRADES_THROW_AWAY
            }
            mk_types::legal_action::ActionUpgradesAction::Skip => {
                crate::vocab::SOURCE_ACTION_UPGRADES_SKIP
            }
        },
        LegalAction::ResolveInitialAaDraft { .. } => SOURCE_INITIAL_AA_DRAFT_CARD,
        LegalAction::ResolveDraftedAaInsert { .. } => SOURCE_DRAFTED_AA_INSERT_CARD,
        LegalAction::AddRampagingHex { .. } => SOURCE_RAMPAGING_CHALLENGE_ADD,
        LegalAction::ConfirmRampagingChallenge => SOURCE_RAMPAGING_CHALLENGE_CONFIRM,

        // === Card Play — context-dependent ===
        LegalAction::PlayCardBasic { .. } => {
            if in_combat { "combat.play_card.basic" } else { "normal.play_card.basic" }
        }
        LegalAction::PlayCardPowered { .. } => {
            if in_combat { "combat.play_card.powered" } else { "normal.play_card.powered" }
        }
        LegalAction::PlayCardSideways { sideways_as, .. } => {
            derive_sideways_source(in_combat, *sideways_as)
        }

        // === Combat-specific ===
        LegalAction::DeclareBlock { .. } => "combat.declare_block",
        LegalAction::ResolveAttack => "combat.resolve_attack",
        LegalAction::EndCombatPhase => "combat.end_phase",
        LegalAction::SpendMoveOnCumbersome { .. } => "combat.cumbersome",
        LegalAction::AssignDamageToHero { .. } => "combat.assign_damage",
        LegalAction::AssignDamageToUnit { .. } => "combat.assign_damage",

        // === Subset selection (attack targets, rethink, meditation, etc.) ===
        LegalAction::SubsetSelect { .. } | LegalAction::SubsetConfirm => {
            // Context from pending state
            let player = &state.players[player_idx];
            if let Some(ActivePending::SubsetSelection(ref ss)) = player.pending.active {
                match &ss.kind {
                    mk_types::pending::SubsetSelectionKind::AttackTargets { .. } => "combat.declare_targets",
                    mk_types::pending::SubsetSelectionKind::ManaSearch { .. } => "normal.tactic.reroll",
                    mk_types::pending::SubsetSelectionKind::Rethink
                    | mk_types::pending::SubsetSelectionKind::MidnightMeditation => "meditation.select",
                    mk_types::pending::SubsetSelectionKind::RestWoundDiscard { .. } => "normal.turn.complete_rest",
                    mk_types::pending::SubsetSelectionKind::DiscardCardsForAttack { .. } => "pending_choice.index",
                }
            } else if in_combat {
                // Lazy attack target selection: no pending yet, but in combat attack phase
                "combat.declare_targets"
            } else {
                "pending_choice.index"
            }
        }

        // === Turn management ===
        LegalAction::EndTurn => {
            if in_combat { "combat.end_phase" } else { "normal.turn.end_turn" }
        }
        LegalAction::DeclareRest => "normal.turn.declare_rest",
        LegalAction::CompleteRest { .. } => "normal.turn.complete_rest",
        LegalAction::AnnounceEndOfRound => "normal.turn.announce_end_round",
        LegalAction::ForfeitTurn => "normal.turn.forfeit",
        LegalAction::Undo => "turn.undo",

        // === Tactics ===
        // RemoveTactic only occurs in multiplayer cooperative VoteOne; reuse the
        // tactics.available source to avoid shifting FEATURE_VOCABULARY_VERSION.
        LegalAction::SelectTactic { .. } | LegalAction::RemoveTactic { .. } => "tactics.available",
        LegalAction::ActivateTactic => "normal.tactic.activate",
        LegalAction::InitiateManaSearch => "normal.tactic.reroll",
        LegalAction::ResolveTacticDecision { data } => {
            derive_tactic_decision_source(data, state, player_idx)
        }

        // === Sites ===
        LegalAction::EnterSite => "normal.site.enter",
        LegalAction::EnterMazePath { .. } => SOURCE_MAZE_PATH,
        LegalAction::AbandonMazeEntry => SOURCE_MAZE_ABANDON,
        LegalAction::InteractSite { .. }
        | LegalAction::HealUnitAtSite { .. } => "normal.site.interact",
        LegalAction::SpendHealingOnHero => crate::vocab::SOURCE_NORMAL_HEALING_POOL_HERO,
        LegalAction::SpendHealingOnUnit { .. } => crate::vocab::SOURCE_NORMAL_HEALING_POOL_UNIT,
        LegalAction::PlunderSite => "plunder_decision.plunder",
        LegalAction::DeclinePlunder => "plunder_decision.decline",
        LegalAction::ResolveGladeWound { choice } => {
            match choice {
                mk_types::enums::GladeWoundChoice::Hand => "glade.hand",
                mk_types::enums::GladeWoundChoice::Discard => "glade.discard",
                mk_types::enums::GladeWoundChoice::Skip => "glade.skip",
            }
        }
        LegalAction::ResolvePityWound { remove_wound } => {
            if *remove_wound {
                crate::vocab::SOURCE_PITY_WOUND_REMOVE
            } else {
                crate::vocab::SOURCE_PITY_WOUND_SKIP
            }
        }
        LegalAction::PickAuctionHero { .. } => crate::vocab::SOURCE_HERO_AUCTION_PICK,
        LegalAction::BidHeroAuction { .. } => crate::vocab::SOURCE_HERO_AUCTION_BID,
        LegalAction::PassHeroAuction => crate::vocab::SOURCE_HERO_AUCTION_PASS,
        LegalAction::SelectInteractiveCombatColor { .. } => {
            crate::vocab::SOURCE_COMBAT_INTERACTIVE_SELECT_COLOR
        }

        // === Units ===
        LegalAction::RecruitUnit { .. } => "normal.units.recruit",
        LegalAction::ActivateUnit { .. } => {
            if in_combat { "combat.units.activate" } else { "normal.units.activate" }
        }

        // === Skills ===
        LegalAction::UseSkill { .. } => {
            if in_combat { "combat.skills.activate" } else { "normal.skills.activate" }
        }
        LegalAction::RotateMasterOfChaosFree => SOURCE_ROTATE_MASTER_OF_CHAOS_FREE,
        LegalAction::ReturnInteractiveSkill { .. } => "normal.skills.return",
        LegalAction::FlipSkillBack { .. } => {
            if in_combat {
                SOURCE_COMBAT_FLIP_SKILL_BACK
            } else {
                SOURCE_NORMAL_FLIP_SKILL_BACK
            }
        }

        // === Pending resolutions ===
        LegalAction::ResolveVolkareAttack { decision } => match decision {
            VolkareAttackDecision::Flee => SOURCE_VOLKARE_FLEE,
            VolkareAttackDecision::FaceVolkareFullTurn => SOURCE_VOLKARE_FULL_TURN,
            VolkareAttackDecision::FaceVolkareLimited => SOURCE_VOLKARE_LIMITED,
        },
        LegalAction::ResolveGhostlyAttack { decision } => match decision {
            GhostlyAttackDecision::FullTurn => SOURCE_GHOSTLY_ATTACK_FULL_TURN,
            GhostlyAttackDecision::LimitedCombat => SOURCE_GHOSTLY_ATTACK_LIMITED,
        },
        LegalAction::ResolveChoice { choice_index } => {
            derive_resolve_choice_source(state, player_idx, *choice_index)
        }
        LegalAction::ResolveDiscardForBonus { .. } => "discard_for_bonus.choice",
        LegalAction::ResolveDecompose { .. } => "decompose.card",
        LegalAction::ResolveSourceOpeningReroll { reroll } => {
            if *reroll { "source_opening.reroll" } else { "source_opening.keep" }
        }
        LegalAction::ResolveTraining { .. } => "training.card",
        LegalAction::ResolveMaximalEffect { .. } => "maximal_effect.card",
        LegalAction::ResolveCardEndTurnEffect { decision } => match decision {
            mk_types::legal_action::CardEndTurnDecision::Accept => "card_end_turn.accept",
            mk_types::legal_action::CardEndTurnDecision::Skip => "card_end_turn.skip",
            mk_types::legal_action::CardEndTurnDecision::SelectDiscard { .. } => "card_end_turn.select_discard",
        },
        LegalAction::ResolveBannerProtection { remove_all } => {
            if *remove_all { "banner_protection.remove" } else { "banner_protection.skip" }
        }

        // === Meditation ===
        LegalAction::ResolveMeditation { place_on_top, .. } => {
            match place_on_top {
                Some(true) => "meditation.place.top",
                Some(false) => "meditation.place.bottom",
                None => "meditation.select",
            }
        }
        LegalAction::MeditationDoneSelecting => "meditation.done",

        // === Level-up ===
        LegalAction::ChooseLevelUpSkill { from_common_pool, .. } => {
            if *from_common_pool { "level_up.common" } else { "level_up.drawn" }
        }
        LegalAction::ChooseLevelUpAdvancedAction { .. } => "level_up.aa",

        // === Cooperative assault ===
        LegalAction::ProposeCooperativeAssault { .. } => "cooperative.propose",
        LegalAction::RespondToCooperativeProposal { .. } => "cooperative.respond",
        LegalAction::CancelCooperativeProposal => "cooperative.cancel",
        LegalAction::ProposeVolkareCoop { .. } => SOURCE_VOLKARE_COOP_PROPOSE,
        LegalAction::RespondToVolkareCoop { .. } => SOURCE_VOLKARE_COOP_RESPOND,
        LegalAction::CancelVolkareCoop => SOURCE_VOLKARE_COOP_CANCEL,
        LegalAction::DeclineVolkareCoopDefense => SOURCE_VOLKARE_COOP_DECLINE_DEFENSE,

        // === Site commerce ===
        LegalAction::BuySpell { .. } => "normal.site.buy_spell",
        LegalAction::LearnAdvancedAction { .. } => "normal.site.buy_aa",
        LegalAction::BuyArtifact => "normal.site.buy_artifact",
        LegalAction::BuyCityAdvancedAction { .. } => "normal.site.buy_city_aa",
        // WHY: Reuse existing SOURCE_VOCAB entry to keep FEATURE_VOCABULARY_VERSION = 30.
        LegalAction::BuyLearningAdvancedAction { .. } => "normal.site.buy_city_aa",
        LegalAction::BuyCityAdvancedActionFromDeck => "normal.site.buy_city_aa_deck",
        LegalAction::AddEliteToOffer => "normal.site.add_elite_to_offer",
        LegalAction::AddRegularUnitToOffer => crate::vocab::SOURCE_ADD_REGULAR_UNIT_TO_OFFER,
        LegalAction::PursueStragglers { .. } => crate::vocab::SOURCE_PURSUE_STRAGGLERS,
        LegalAction::SelectArtifact { .. } => "pending.select_artifact",
        LegalAction::BurnMonastery => "normal.site.burn_monastery",
        LegalAction::ActivateMagicalGlade { .. } => SOURCE_ACTIVATE_MAGICAL_GLADE,
        LegalAction::PerformIncantation => SOURCE_PERFORM_INCANTATION,
        LegalAction::AltarTribute { .. } => "normal.site.altar_tribute",
        LegalAction::SealGraveyard { .. } => SOURCE_SEAL_GRAVEYARD,
        LegalAction::SkipFreeExplore => SOURCE_FREE_EXPLORE_SKIP,
        LegalAction::AssignBanner { .. } => "normal.assign_banner",
        LegalAction::UseBannerCourage { .. } => "combat.use_banner_courage",
        LegalAction::UseBannerFear { .. } => "combat.banner_fear",
        LegalAction::SelectReward { .. } => "pending_reward.card",
        LegalAction::ResolveBookOfWisdom { .. } => "book_of_wisdom.card",
        LegalAction::ResolveTomeOfAllSpells { .. } => "tome_of_all_spells.card",
        LegalAction::ResolveCircletOfProficiency { .. } => "circlet_of_proficiency.card",
        LegalAction::ConvertMoveToAttack { .. } => "combat.convert_move_to_attack",
        LegalAction::ConvertInfluenceToBlock { .. } => "combat.convert_influence_to_block",
        LegalAction::ApplyBlockBoost { .. } => "combat.apply_block_boost",
        LegalAction::PayHeroesAssaultInfluence => "combat.heroes_assault_payment",
        LegalAction::PayThugsDamageInfluence { .. } => "combat.thugs_payment",
        LegalAction::ResolveUnitMaintenance { keep_unit, .. } => {
            if *keep_unit { "unit_maintenance.keep" } else { "unit_maintenance.disband" }
        }
        LegalAction::ResolveHexCostReduction { .. } => "hex_cost_reduction.coordinate",
        LegalAction::ResolveTerrainCostReduction { .. } => "terrain_cost_reduction.terrain",
        LegalAction::ResolveCrystalRollColor { .. } => "crystal_roll.color",
        LegalAction::ForfeitUnitReward => "unit_reward.forfeit",
        LegalAction::DisbandUnitForReward { .. } => "unit_reward.disband",
        LegalAction::BeginInteraction => "normal.site.begin_interaction",
        LegalAction::BeginPeacefulMomentHealing => "normal.begin_peaceful_moment_healing",

        // === Faction tokens ===
        LegalAction::UseFactionToken { .. } => {
            if in_combat { "combat.faction_tokens.activate" } else { "normal.faction_tokens.activate" }
        }
        LegalAction::DiscardFactionTokenForBonus { bonus, .. } => match bonus {
            FactionTokenDiscardBonus::Fame => "normal.faction_tokens.discard_fame",
            FactionTokenDiscardBonus::Influence => "normal.faction_tokens.discard_influence",
        },

        // === PvP ===
        LegalAction::InitiatePvp { .. } => SOURCE_NORMAL_PVP_INITIATE,
        LegalAction::ChoosePvpAttendance { attendance } => match attendance {
            mk_types::enums::PvpDefenderAttendance::Full => SOURCE_PVP_ATTENDANCE_FULL,
            mk_types::enums::PvpDefenderAttendance::Partial => SOURCE_PVP_ATTENDANCE_PARTIAL,
        },
        LegalAction::AssignPvpDamageToHero | LegalAction::AssignPvpDamageToUnit { .. } => {
            "combat.assign_damage"
        }
        LegalAction::StealPvpArtifact { location, .. } => match location {
            mk_types::enums::PvpArtifactLocation::Discard => {
                crate::vocab::SOURCE_PVP_MELEE_STEAL_DISCARD
            }
            mk_types::enums::PvpArtifactLocation::PlayArea => {
                crate::vocab::SOURCE_PVP_MELEE_STEAL_PLAY_AREA
            }
            mk_types::enums::PvpArtifactLocation::WoundedUnit => {
                crate::vocab::SOURCE_PVP_MELEE_STEAL_WOUNDED_UNIT
            }
        },
        LegalAction::ForcePvpRetreat { .. } => crate::vocab::SOURCE_PVP_MELEE_FORCE_RETREAT,
        LegalAction::RemoveMagicalSeal { .. } => {
            if in_combat {
                crate::vocab::SOURCE_COMBAT_REMOVE_MAGICAL_SEAL
            } else {
                crate::vocab::SOURCE_NORMAL_REMOVE_MAGICAL_SEAL
            }
        }
    }
}

/// Derive source for sideways card plays (8 possible strings).
fn derive_sideways_source(in_combat: bool, sideways_as: SidewaysAs) -> &'static str {
    match (in_combat, sideways_as) {
        (false, SidewaysAs::Move) => "normal.play_card.sideways.move",
        (false, SidewaysAs::Influence) => "normal.play_card.sideways.influence",
        (false, SidewaysAs::Attack) => "normal.play_card.sideways.attack",
        (false, SidewaysAs::Block) => "normal.play_card.sideways.block",
        (true, SidewaysAs::Move) => "combat.play_card.sideways.move",
        (true, SidewaysAs::Influence) => "combat.play_card.sideways.influence",
        (true, SidewaysAs::Attack) => "combat.play_card.sideways.attack",
        (true, SidewaysAs::Block) => "combat.play_card.sideways.block",
    }
}

/// Derive source for tactic decision resolutions.
fn derive_tactic_decision_source(
    data: &mk_types::legal_action::TacticDecisionData,
    state: &GameState,
    player_idx: usize,
) -> &'static str {
    let player = &state.players[player_idx];
    match &player.pending.active {
        Some(ActivePending::TacticDecision(td)) => match td {
            PendingTacticDecision::ManaSteal => "pending_tactic_decision.die",
            PendingTacticDecision::Preparation { .. } => {
                match data {
                    mk_types::legal_action::TacticDecisionData::Preparation { deck_card_index } => {
                        match deck_card_index {
                            0 => "pending_tactic_decision.cards.0",
                            1 => "pending_tactic_decision.cards.1",
                            2 => "pending_tactic_decision.cards.2",
                            3 => "pending_tactic_decision.cards.3",
                            _ => "pending_tactic_decision.card",
                        }
                    }
                    _ => "pending_tactic_decision.card",
                }
            }
            PendingTacticDecision::SparingPower => {
                match data {
                    mk_types::legal_action::TacticDecisionData::SparingPowerStash => "pending_tactic_decision.sparing.stash",
                    mk_types::legal_action::TacticDecisionData::SparingPowerTake => "pending_tactic_decision.sparing.take",
                    _ => "pending_tactic_decision.card",
                }
            }
            PendingTacticDecision::LongNight { .. } => match data {
                mk_types::legal_action::TacticDecisionData::LongNightActivate => {
                    "normal.tactic.activate"
                }
                mk_types::legal_action::TacticDecisionData::LongNightSkip => "turn.end_turn",
                _ => "pending_tactic_decision.card",
            },
        },
        _ => "pending_tactic_decision.card",
    }
}

/// Derive source for RESOLVE_CHOICE actions based on the pending choice's option effect type.
fn derive_resolve_choice_source(
    state: &GameState,
    player_idx: usize,
    choice_index: usize,
) -> &'static str {
    let player = &state.players[player_idx];
    if let Some(ActivePending::Choice(ref choice)) = player.pending.active {
        if let Some(option) = choice.options.get(choice_index) {
            return effect_to_source_str(option);
        }
    }
    // Also check UnitAbilityChoice
    if let Some(ActivePending::UnitAbilityChoice { ref options, .. }) = player.pending.active {
        if choice_index < options.len() {
            return match &options[choice_index] {
                mk_types::pending::UnitAbilityChoiceOption::GainMove { .. } => "pending_choice.gain_move",
                mk_types::pending::UnitAbilityChoiceOption::GainInfluence { .. } => "pending_choice.gain_influence",
                mk_types::pending::UnitAbilityChoiceOption::GainAttack { .. } => "pending_choice.gain_attack",
                mk_types::pending::UnitAbilityChoiceOption::GainBlock { .. } => "pending_choice.gain_block",
                mk_types::pending::UnitAbilityChoiceOption::GainManaToken { .. } => "pending_choice.gain_mana_token",
                mk_types::pending::UnitAbilityChoiceOption::GainColdFireAttack { .. } => "pending_choice.gain_coldfire_attack",
                mk_types::pending::UnitAbilityChoiceOption::GainColdFireBlock { .. } => "pending_choice.gain_coldfire_block",
                mk_types::pending::UnitAbilityChoiceOption::TransformAttacksToColdFire => "pending_choice.transform_attacks_coldfire",
                mk_types::pending::UnitAbilityChoiceOption::AddSiegeToAllAttacks => "pending_choice.add_siege_to_attacks",
                mk_types::pending::UnitAbilityChoiceOption::ScoutPeekHex { .. } => "pending_choice.scout_peek_hex",
                mk_types::pending::UnitAbilityChoiceOption::ScoutPeekPile { .. } => "pending_choice.scout_peek_pile",
            };
        }
    }
    "pending_choice.index"
}

/// Map a CardEffect variant to a source string for RESOLVE_CHOICE enrichment.
fn effect_to_source_str(effect: &CardEffect) -> &'static str {
    match effect {
        CardEffect::GainMove { .. } => "pending_choice.gain_move",
        CardEffect::GainAttack { .. }
        | CardEffect::AttackWithDefeatBonus { .. } => "pending_choice.gain_attack",
        CardEffect::GainBlock { .. } => "pending_choice.gain_block",
        CardEffect::GainHealing { .. } => "pending_choice.gain_healing",
        CardEffect::GainInfluence { .. } => "pending_choice.gain_influence",
        CardEffect::GainMana { .. } => "pending_choice.gain_mana",
        CardEffect::DrawCards { .. } => "pending_choice.draw_cards",
        CardEffect::GainFame { .. } => "pending_choice.gain_fame",
        CardEffect::GainCrystal { .. }
        | CardEffect::ConvertManaToCrystal => "pending_choice.gain_crystal",
        CardEffect::ApplyModifier { .. } => "pending_choice.apply_modifier",
        CardEffect::ChangeReputation { .. } => "pending_choice.change_reputation",
        CardEffect::Noop => "pending_choice.noop",
        CardEffect::CardBoost { .. } => "pending_choice.card_boost",
        CardEffect::ReadyUnit { .. }
        | CardEffect::ReadyUnitsBudget { .. }
        | CardEffect::ReadyUnitsForInfluence { .. } => "pending_choice.ready_unit",
        CardEffect::Compound { .. } => "pending_choice.compound",
        CardEffect::Conditional { .. } => "pending_choice.conditional",
        CardEffect::Scaling { .. } => "pending_choice.scaling",
        _ => "pending_choice.index",
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use mk_engine::setup::{create_solo_game, place_initial_tiles};
    use mk_types::effect::{EffectCondition, ScalingFactor};
    use mk_types::enums::{
        BasicManaColor, CombatType, Element, EnemyColor, GladeWoundChoice, Hero, ManaColor,
        RoundPhase, Terrain,
    };
    use mk_types::hex::HexCoord;
    use mk_types::ids::{CardId, CombatInstanceId, SkillId, TacticId, UnitId, UnitInstanceId};
    use mk_types::legal_action::{CardEndTurnDecision, TacticDecisionData};
    use mk_types::modifier::{
        CombatValueType, ModifierDuration, ModifierEffect, ModifierScope, TerrainOrAll,
    };
    use mk_types::pending::{
        AltemMagesManaScaling, ChoiceResolution, PendingChoice, SubsetSelectionKind,
        SubsetSelectionState, UnitAbilityChoiceOption,
    };
    use mk_types::state::CombatState;

    use super::*;
    use mk_data::cards::CARD_MARCH;
    use mk_data::skills::SKILL_ARYTHEA_DARK_PATHS;
    use mk_data::tactics::TACTIC_EARLY_BIRD;
    use mk_data::units::UNIT_PEASANTS;

    const TEST_UNIT_INST_ID: &str = "unit_0";
    const TEST_ENEMY_INST_ID: &str = "enemy_0";

    fn base_state(in_combat: bool) -> GameState {
        let mut state = create_solo_game(1, Hero::Arythea);
        place_initial_tiles(&mut state);
        state.round_phase = RoundPhase::PlayerTurns;
        if in_combat {
            state.combat = Some(Box::new(CombatState::default()));
        }
        state
    }

    #[test]
    fn derived_sources_match_source_vocab_exactly() {
        let card_id = CardId::from(CARD_MARCH);
        let unit_id = UnitId::from(UNIT_PEASANTS);
        let unit_inst = UnitInstanceId::from(TEST_UNIT_INST_ID);
        let enemy_inst = CombatInstanceId::from(TEST_ENEMY_INST_ID);
        let skill_id = SkillId::from(SKILL_ARYTHEA_DARK_PATHS);
        let tactic_id = TacticId::from(TACTIC_EARLY_BIRD);
        let hex = HexCoord::new(0, 0);

        let mut cases: Vec<(GameState, LegalAction)> = Vec::new();
        let mut add = |state: GameState, action: LegalAction| cases.push((state, action));

        // Movement, exploration, combat-independent legal actions
        for action in [
            LegalAction::Move { target: hex, cost: 2 },
            LegalAction::Explore { target_center: hex },
            LegalAction::ChallengeRampaging { hex },
            LegalAction::DeclareBlock {
                enemy_instance_id: enemy_inst.clone(),
                attack_index: 0,
            },
            LegalAction::ResolveAttack,
            LegalAction::EndCombatPhase,
            LegalAction::SpendMoveOnCumbersome {
                enemy_instance_id: enemy_inst.clone(),
            },
            LegalAction::AssignDamageToHero {
                enemy_index: 0,
                attack_index: 0,
            },
            LegalAction::AssignDamageToUnit {
                enemy_index: 0,
                attack_index: 0,
                unit_instance_id: unit_inst.clone(),
            },
            LegalAction::DeclareRest,
            LegalAction::CompleteRest {
                discard_hand_index: None,
            },
            LegalAction::AnnounceEndOfRound,
            LegalAction::ForfeitTurn,
            LegalAction::Undo,
            LegalAction::SelectTactic { tactic_id },
            LegalAction::ActivateTactic,
            LegalAction::InitiateManaSearch,
            LegalAction::EnterSite,
            LegalAction::EnterMazePath { path: mk_types::enums::MazePath::Short },
            LegalAction::AbandonMazeEntry,
            LegalAction::InteractSite { healing: 1 },
            LegalAction::SpendHealingOnHero,
            LegalAction::SpendHealingOnUnit {
                unit_instance_id: UnitInstanceId::from("u0"),
            },
            LegalAction::PlunderSite,
            LegalAction::DeclinePlunder,
            LegalAction::ResolveVolkareAttack { decision: VolkareAttackDecision::Flee },
            LegalAction::ResolveVolkareAttack { decision: VolkareAttackDecision::FaceVolkareFullTurn },
            LegalAction::ResolveVolkareAttack { decision: VolkareAttackDecision::FaceVolkareLimited },
            LegalAction::ResolveGhostlyAttack { decision: GhostlyAttackDecision::FullTurn },
            LegalAction::ResolveGhostlyAttack { decision: GhostlyAttackDecision::LimitedCombat },
            LegalAction::ResolveGladeWound {
                choice: GladeWoundChoice::Hand,
            },
            LegalAction::ResolveGladeWound {
                choice: GladeWoundChoice::Discard,
            },
            LegalAction::ResolveGladeWound {
                choice: GladeWoundChoice::Skip,
            },
            LegalAction::ResolvePityWound { remove_wound: true },
            LegalAction::ResolvePityWound { remove_wound: false },
            LegalAction::PickAuctionHero { hero: mk_types::enums::Hero::Arythea },
            LegalAction::BidHeroAuction { fame: 2 },
            LegalAction::PassHeroAuction,
            LegalAction::SelectInteractiveCombatColor {
                color: mk_types::enums::ManaColor::White,
            },
            LegalAction::RecruitUnit {
                unit_id: unit_id.clone(),
                offer_index: 0,
                influence_cost: 3,
                use_bonds_of_loyalty: false,
                discount_reputation_penalty: 0,
                mana_color: None,
            },
            LegalAction::RecruitUnit {
                unit_id: unit_id.clone(),
                offer_index: 0,
                influence_cost: 0,
                use_bonds_of_loyalty: true,
                discount_reputation_penalty: 0,
                mana_color: None,
            },
            LegalAction::ReturnInteractiveSkill {
                skill_id: skill_id.clone(),
            },
            LegalAction::RotateMasterOfChaosFree,
            LegalAction::ResolveDiscardForBonus {
                choice_index: 0,
                discard_count: 1,
            },
            LegalAction::ResolveDecompose { hand_index: 0 },
            LegalAction::ResolveSourceOpeningReroll { reroll: true },
            LegalAction::ResolveSourceOpeningReroll { reroll: false },
            LegalAction::ResolveTraining { selection_index: 0 },
            LegalAction::ResolveMaximalEffect { hand_index: 0 },
            LegalAction::ResolveCardEndTurnEffect {
                decision: CardEndTurnDecision::Accept,
            },
            LegalAction::ResolveCardEndTurnEffect {
                decision: CardEndTurnDecision::Skip,
            },
            LegalAction::ResolveCardEndTurnEffect {
                decision: CardEndTurnDecision::SelectDiscard {
                    discard_index: Some(0),
                },
            },
            LegalAction::ResolveBannerProtection { remove_all: true },
            LegalAction::ResolveBannerProtection { remove_all: false },
            LegalAction::ResolveMeditation {
                selection_index: 0,
                place_on_top: Some(true),
            },
            LegalAction::ResolveMeditation {
                selection_index: 0,
                place_on_top: Some(false),
            },
            LegalAction::ResolveMeditation {
                selection_index: 0,
                place_on_top: None,
            },
            LegalAction::MeditationDoneSelecting,
            LegalAction::ChooseLevelUpSkill {
                skill_index: 0,
                from_common_pool: true,
            },
            LegalAction::ChooseLevelUpSkill {
                skill_index: 0,
                from_common_pool: false,
            },
            LegalAction::ChooseLevelUpAdvancedAction {
                advanced_action_id: card_id.clone(),
            },
            LegalAction::ProposeCooperativeAssault {
                hex_coord: hex,
                invited_player_idxs: vec![],
                distribution: vec![],
            },
            LegalAction::RespondToCooperativeProposal { accept: true },
            LegalAction::CancelCooperativeProposal,
            LegalAction::ProposeVolkareCoop {
                invited_player_idxs: vec![],
                distribution: vec![],
            },
            LegalAction::RespondToVolkareCoop { accept: true },
            LegalAction::CancelVolkareCoop,
            LegalAction::DeclineVolkareCoopDefense,
            LegalAction::InitiatePvp {
                target_player_id: mk_types::ids::PlayerId::from("player_1"),
            },
            LegalAction::ChoosePvpAttendance {
                attendance: mk_types::enums::PvpDefenderAttendance::Full,
            },
            LegalAction::ChoosePvpAttendance {
                attendance: mk_types::enums::PvpDefenderAttendance::Partial,
            },
            LegalAction::AssignPvpDamageToHero,
            LegalAction::AssignPvpDamageToUnit {
                unit_instance_id: mk_types::ids::UnitInstanceId::from("unit_0"),
            },
            LegalAction::StealPvpArtifact {
                card_id: card_id.clone(),
                location: mk_types::enums::PvpArtifactLocation::Discard,
                unit_instance_id: None,
            },
            LegalAction::StealPvpArtifact {
                card_id: card_id.clone(),
                location: mk_types::enums::PvpArtifactLocation::PlayArea,
                unit_instance_id: None,
            },
            LegalAction::StealPvpArtifact {
                card_id: card_id.clone(),
                location: mk_types::enums::PvpArtifactLocation::WoundedUnit,
                unit_instance_id: Some(mk_types::ids::UnitInstanceId::from("unit_0")),
            },
            LegalAction::ForcePvpRetreat {
                destination: hex,
                cost: 2,
            },
            LegalAction::BuySpell {
                card_id: card_id.clone(),
                offer_index: 0,
                mana_color: BasicManaColor::Red,
            },
            LegalAction::LearnAdvancedAction {
                card_id: card_id.clone(),
                offer_index: 0,
            },
            LegalAction::BuyArtifact,
            LegalAction::BuyCityAdvancedAction {
                card_id: card_id.clone(),
                offer_index: 0,
            },
            LegalAction::BuyCityAdvancedActionFromDeck,
            LegalAction::BuyLearningAdvancedAction {
                card_id: card_id.clone(),
                offer_index: 0,
                destination: mk_types::modifier::LearningDestination::Discard,
            },
            LegalAction::BuyLearningAdvancedAction {
                card_id: card_id.clone(),
                offer_index: 0,
                destination: mk_types::modifier::LearningDestination::Hand,
            },
            LegalAction::AddEliteToOffer,
            LegalAction::AddRegularUnitToOffer,
            LegalAction::PursueStragglers {
                target: mk_types::enums::PursuitTarget::Green,
            },
            LegalAction::SelectArtifact {
                card_id: card_id.clone(),
            },
            LegalAction::BurnMonastery,
            LegalAction::ActivateMagicalGlade { replace_player: None },
            LegalAction::PerformIncantation,
            LegalAction::AltarTribute {
                mana_sources: vec![],
            },
            LegalAction::SealGraveyard {
                mana_source: mk_types::legal_action::ManaSourceInfo {
                    source_type: mk_types::enums::ManaSourceType::Token,
                    color: mk_types::enums::ManaColor::Black,
                    die_id: None,
                },
            },
            LegalAction::SkipFreeExplore,
            LegalAction::AssignBanner {
                hand_index: 0,
                card_id: card_id.clone(),
                unit_instance_id: unit_inst.clone(),
            },
            LegalAction::UseBannerCourage {
                unit_instance_id: unit_inst.clone(),
            },
            LegalAction::UseBannerFear {
                unit_instance_id: unit_inst.clone(),
                enemy_instance_id: enemy_inst,
                attack_index: 0,
            },
            LegalAction::SelectReward {
                card_id: card_id.clone(),
                reward_index: 0,
                unit_id: None,
            },
            LegalAction::ResolveBookOfWisdom { selection_index: 0 },
            LegalAction::ResolveTomeOfAllSpells { selection_index: 0 },
            LegalAction::ResolveCircletOfProficiency { selection_index: 0 },
            LegalAction::ConvertMoveToAttack {
                move_points: 1,
                attack_type: CombatValueType::Attack,
            },
            LegalAction::ConvertInfluenceToBlock {
                influence_points: 1,
                element: None,
            },
            LegalAction::ApplyBlockBoost {
                element: Element::Physical,
            },
            LegalAction::PayHeroesAssaultInfluence,
            LegalAction::PayThugsDamageInfluence {
                unit_instance_id: unit_inst.clone(),
            },
            LegalAction::ResolveUnitMaintenance {
                unit_instance_id: unit_inst.clone(),
                keep_unit: true,
                crystal_color: None,
                new_mana_token_color: None,
            },
            LegalAction::ResolveUnitMaintenance {
                unit_instance_id: unit_inst.clone(),
                keep_unit: false,
                crystal_color: None,
                new_mana_token_color: None,
            },
            LegalAction::ResolveHexCostReduction { coordinate: hex },
            LegalAction::AddRampagingHex { hex },
            LegalAction::ConfirmRampagingChallenge,
            LegalAction::EndMovement,
            LegalAction::ResolvePursuitMove { target: hex },
            LegalAction::UndergroundTravel { target: hex, cost: 2 },
            LegalAction::SelectSecretSiteHex { coord: hex },
            LegalAction::ResolveHigherLevelDraft {
                action: mk_types::legal_action::HigherLevelDraftAction::ClaimFreeAdvancedAction {
                    index: 0,
                },
            },
            LegalAction::ResolveHigherLevelDraft {
                action: mk_types::legal_action::HigherLevelDraftAction::BuyAdvancedAction {
                    index: 0,
                },
            },
            LegalAction::ResolveHigherLevelDraft {
                action: mk_types::legal_action::HigherLevelDraftAction::BuyUnit {
                    index: 0,
                    mana_color: None,
                },
            },
            LegalAction::ResolveHigherLevelDraft {
                action: mk_types::legal_action::HigherLevelDraftAction::BuySpell {
                    index: 0,
                    use_crystal: false,
                },
            },
            LegalAction::ResolveHigherLevelDraft {
                action: mk_types::legal_action::HigherLevelDraftAction::BuyArtifact { index: 0 },
            },
            LegalAction::ResolveHigherLevelDraft {
                action: mk_types::legal_action::HigherLevelDraftAction::BuyCrystal {
                    color: mk_types::enums::BasicManaColor::Red,
                },
            },
            LegalAction::ResolveHigherLevelDraft {
                action: mk_types::legal_action::HigherLevelDraftAction::Finish,
            },
            LegalAction::ResolveActionUpgrades {
                action: mk_types::legal_action::ActionUpgradesAction::PickAdvancedAction {
                    aa_index: 0,
                },
            },
            LegalAction::ResolveActionUpgrades {
                action: mk_types::legal_action::ActionUpgradesAction::ThrowAwayCard {
                    card_index: 0,
                },
            },
            LegalAction::ResolveActionUpgrades {
                action: mk_types::legal_action::ActionUpgradesAction::Skip,
            },
            LegalAction::ResolveInitialAaDraft { selection_index: 0 },
            LegalAction::ResolveDraftedAaInsert { selection_index: 0 },
            LegalAction::ResolveControlOverOffers {
                remove_middle_aa: false,
                remove_middle_spell: false,
            },
            LegalAction::ResolveTerrainCostReduction {
                terrain: Terrain::Plains,
            },
            LegalAction::ResolveCrystalRollColor {
                color: BasicManaColor::Red,
            },
            LegalAction::ForfeitUnitReward,
            LegalAction::DisbandUnitForReward {
                unit_instance_id: unit_inst.clone(),
                reward_unit_id: unit_id,
            },
            LegalAction::BeginInteraction,
            LegalAction::BeginPeacefulMomentHealing,
        ] {
            add(base_state(false), action);
        }

        // Combat vs non-combat context-dependent actions
        for in_combat in [false, true] {
            add(
                base_state(in_combat),
                LegalAction::RemoveMagicalSeal {
                    row: 3,
                    mana_color: mk_types::enums::ManaColor::Red,
                },
            );
            add(
                base_state(in_combat),
                LegalAction::PlayCardBasic {
                    hand_index: 0,
                    card_id: card_id.clone(),
                },
            );
            add(
                base_state(in_combat),
                LegalAction::PlayCardPowered {
                    hand_index: 0,
                    card_id: card_id.clone(),
                    mana_color: Some(BasicManaColor::Red),
                },
            );
            for sideways_as in [
                SidewaysAs::Move,
                SidewaysAs::Influence,
                SidewaysAs::Attack,
                SidewaysAs::Block,
            ] {
                add(
                    base_state(in_combat),
                    LegalAction::PlayCardSideways {
                        hand_index: 0,
                        card_id: card_id.clone(),
                        sideways_as,
                    },
                );
            }
            add(base_state(in_combat), LegalAction::EndTurn);
            add(
                base_state(in_combat),
                LegalAction::ActivateUnit {
                    unit_instance_id: unit_inst.clone(),
                    ability_index: 0,
                },
            );
            add(
                base_state(in_combat),
                LegalAction::UseSkill {
                    skill_id: skill_id.clone(),
                },
            );
            add(
                base_state(in_combat),
                LegalAction::FlipSkillBack {
                    skill_id: skill_id.clone(),
                },
            );
            add(
                base_state(in_combat),
                LegalAction::UseFactionToken {
                    token_id: mk_types::ids::FactionTokenId::from(
                        mk_data::faction_tokens::FIRE_GEM,
                    ),
                },
            );
        }
        add(
            base_state(false),
            LegalAction::DiscardFactionTokenForBonus {
                token_id: mk_types::ids::FactionTokenId::from(
                    mk_data::faction_tokens::FIRE_GEM,
                ),
                bonus: FactionTokenDiscardBonus::Fame,
            },
        );
        add(
            base_state(false),
            LegalAction::DiscardFactionTokenForBonus {
                token_id: mk_types::ids::FactionTokenId::from(
                    mk_data::faction_tokens::FIRE_GEM,
                ),
                bonus: FactionTokenDiscardBonus::Influence,
            },
        );

        // Subset selection branches
        for kind in [
            SubsetSelectionKind::AttackTargets {
                attack_type: CombatType::Melee,
                eligible_instance_ids: vec![],
            },
            SubsetSelectionKind::ManaSearch {
                rerollable_die_indices: vec![],
            },
            SubsetSelectionKind::Rethink,
            SubsetSelectionKind::RestWoundDiscard {
                wound_hand_indices: vec![],
            },
            SubsetSelectionKind::DiscardCardsForAttack {
                eligible_hand_indices: vec![],
                attack_per_card: 3,
                combat_type: CombatType::Melee,
                element: mk_types::enums::Element::Physical,
                source_card_id: None,
            },
        ] {
            let mut s = base_state(false);
            s.players[0].pending.active = Some(ActivePending::SubsetSelection(
                SubsetSelectionState {
                    kind,
                    pool_size: 1,
                    max_selections: 1,
                    min_selections: 0,
                    selected: vec![],
                },
            ));
            add(s, LegalAction::SubsetSelect { index: 0 });
        }
        add(base_state(false), LegalAction::SubsetConfirm);

        // Tactic decisions
        for (pending_td, data) in [
            (
                PendingTacticDecision::ManaSteal,
                TacticDecisionData::ManaSteal { die_index: 0 },
            ),
            (
                PendingTacticDecision::Preparation {
                    deck_snapshot: vec![],
                },
                TacticDecisionData::Preparation { deck_card_index: 0 },
            ),
            (
                PendingTacticDecision::Preparation {
                    deck_snapshot: vec![],
                },
                TacticDecisionData::Preparation { deck_card_index: 1 },
            ),
            (
                PendingTacticDecision::Preparation {
                    deck_snapshot: vec![],
                },
                TacticDecisionData::Preparation { deck_card_index: 2 },
            ),
            (
                PendingTacticDecision::Preparation {
                    deck_snapshot: vec![],
                },
                TacticDecisionData::Preparation { deck_card_index: 3 },
            ),
            (
                PendingTacticDecision::Preparation {
                    deck_snapshot: vec![],
                },
                TacticDecisionData::Preparation { deck_card_index: 4 },
            ),
            (
                PendingTacticDecision::SparingPower,
                TacticDecisionData::SparingPowerStash,
            ),
            (
                PendingTacticDecision::SparingPower,
                TacticDecisionData::SparingPowerTake,
            ),
            (
                PendingTacticDecision::LongNight { draw_limit: 3 },
                TacticDecisionData::LongNightActivate,
            ),
            (
                PendingTacticDecision::LongNight { draw_limit: 3 },
                TacticDecisionData::LongNightSkip,
            ),
        ] {
            let mut s = base_state(false);
            s.players[0].pending.active = Some(ActivePending::TacticDecision(pending_td));
            add(s, LegalAction::ResolveTacticDecision { data });
        }

        // ResolveChoice options (CardEffect variants + fallback)
        let choice_effects = vec![
            CardEffect::GainMove { amount: 2 },
            CardEffect::GainAttack {
                amount: 2,
                combat_type: CombatType::Melee,
                element: Element::Physical,
            },
            CardEffect::GainBlock {
                amount: 2,
                element: Element::Physical,
            },
            CardEffect::GainHealing { amount: 1 },
            CardEffect::GainInfluence { amount: 2 },
            CardEffect::GainMana {
                color: ManaColor::Red,
                amount: 1,
            },
            CardEffect::DrawCards { count: 1 },
            CardEffect::GainFame { amount: 1 },
            CardEffect::GainCrystal { color: None },
            CardEffect::ApplyModifier {
                effect: ModifierEffect::TerrainSafe {
                    terrain: TerrainOrAll::All,
                },
                duration: ModifierDuration::Turn,
                scope: ModifierScope::SelfScope,
            },
            CardEffect::ChangeReputation { amount: 1 },
            CardEffect::Noop,
            CardEffect::CardBoost { bonus: 1 },
            CardEffect::ReadyUnit { max_level: 2 },
            CardEffect::Compound { effects: vec![] },
            CardEffect::Conditional {
                condition: EffectCondition::InCombat,
                then_effect: Box::new(CardEffect::Noop),
                else_effect: None,
            },
            CardEffect::Scaling {
                factor: ScalingFactor::PerEnemy,
                base_effect: Box::new(CardEffect::Noop),
                bonus_per_count: None,
                maximum: None,
            },
            CardEffect::TakeWound,
        ];
        for (idx, _) in choice_effects.iter().enumerate() {
            let mut s = base_state(false);
            s.players[0].pending.active = Some(ActivePending::Choice(PendingChoice {
                card_id: Some(card_id.clone()),
                skill_id: None,
                unit_instance_id: None,
                options: choice_effects.clone(),
                continuation: vec![],
                movement_bonus_applied: false,
                resolution: ChoiceResolution::Standard,
            }));
            add(s, LegalAction::ResolveChoice { choice_index: idx });
        }

        // UnitAbilityChoice options
        let unit_options = vec![
            UnitAbilityChoiceOption::GainMove { value: 2 },
            UnitAbilityChoiceOption::GainInfluence { value: 2 },
            UnitAbilityChoiceOption::GainAttack {
                value: 2,
                element: Element::Physical,
            },
            UnitAbilityChoiceOption::GainBlock {
                value: 2,
                element: Element::Physical,
            },
            UnitAbilityChoiceOption::GainManaToken {
                color: BasicManaColor::Red,
            },
            UnitAbilityChoiceOption::GainColdFireAttack {
                value: 4,
                mana_cost: AltemMagesManaScaling::Free,
            },
            UnitAbilityChoiceOption::GainColdFireBlock {
                value: 4,
                mana_cost: AltemMagesManaScaling::Free,
            },
            UnitAbilityChoiceOption::TransformAttacksToColdFire,
            UnitAbilityChoiceOption::AddSiegeToAllAttacks,
            UnitAbilityChoiceOption::ScoutPeekHex {
                coord: hex,
                enemy_index: 0,
                fame_bonus: 1,
            },
            UnitAbilityChoiceOption::ScoutPeekPile {
                color: EnemyColor::Green,
                fame_bonus: 1,
            },
        ];
        for (idx, _) in unit_options.iter().enumerate() {
            let mut s = base_state(false);
            s.players[0].pending.active = Some(ActivePending::UnitAbilityChoice {
                unit_instance_id: unit_inst.clone(),
                options: unit_options.clone(),
                wound_self: false,
                remaining_choices: 0,
            });
            add(s, LegalAction::ResolveChoice { choice_index: idx });
        }

        let mut derived = BTreeSet::new();
        for (state, action) in &cases {
            let src_str = derive_source_str(action, state, 0);
            let src_id = derive_source(action, state, 0);
            assert!(
                src_id > 0,
                "derived source '{src_str}' for {action:?} mapped to <UNK>"
            );
            assert_eq!(SOURCE_VOCAB.decode(src_id), Some(src_str));
            derived.insert(src_str);
        }

        let vocab_entries: BTreeSet<&str> = SOURCE_VOCAB.values().iter().copied().collect();
        assert_eq!(derived, vocab_entries);

        // Verify FlipSkillBack maps to distinct normal vs combat source IDs (not swapped).
        let flip_action = LegalAction::FlipSkillBack {
            skill_id: SkillId::from(mk_data::skills::SKILL_KRANG_ARCANE_DISGUISE),
        };
        assert_eq!(
            derive_source(&flip_action, &base_state(false), 0),
            SOURCE_VOCAB.encode(SOURCE_NORMAL_FLIP_SKILL_BACK)
        );
        assert_eq!(
            derive_source(&flip_action, &base_state(true), 0),
            SOURCE_VOCAB.encode(SOURCE_COMBAT_FLIP_SKILL_BACK)
        );

        // Verify each new PvP damage / steal / retreat action maps to its exact source (not swapped).
        let dummy_card = CardId::from(mk_data::cards::CARD_RUBY_RING);
        assert_eq!(
            derive_source_str(&LegalAction::AssignPvpDamageToHero, &base_state(true), 0),
            "combat.assign_damage"
        );
        assert_eq!(
            derive_source_str(
                &LegalAction::AssignPvpDamageToUnit {
                    unit_instance_id: unit_inst.clone(),
                },
                &base_state(true),
                0
            ),
            "combat.assign_damage"
        );
        assert_eq!(
            derive_source_str(
                &LegalAction::StealPvpArtifact {
                    card_id: dummy_card.clone(),
                    location: mk_types::enums::PvpArtifactLocation::Discard,
                    unit_instance_id: None,
                },
                &base_state(true),
                0
            ),
            crate::vocab::SOURCE_PVP_MELEE_STEAL_DISCARD
        );
        assert_eq!(
            derive_source_str(
                &LegalAction::StealPvpArtifact {
                    card_id: dummy_card.clone(),
                    location: mk_types::enums::PvpArtifactLocation::PlayArea,
                    unit_instance_id: None,
                },
                &base_state(true),
                0
            ),
            crate::vocab::SOURCE_PVP_MELEE_STEAL_PLAY_AREA
        );
        assert_eq!(
            derive_source_str(
                &LegalAction::StealPvpArtifact {
                    card_id: dummy_card,
                    location: mk_types::enums::PvpArtifactLocation::WoundedUnit,
                    unit_instance_id: Some(unit_inst),
                },
                &base_state(true),
                0
            ),
            crate::vocab::SOURCE_PVP_MELEE_STEAL_WOUNDED_UNIT
        );
        assert_eq!(
            derive_source_str(
                &LegalAction::ForcePvpRetreat {
                    destination: hex,
                    cost: 2,
                },
                &base_state(true),
                0
            ),
            crate::vocab::SOURCE_PVP_MELEE_FORCE_RETREAT
        );
    }

    #[test]
    fn remove_magical_seal_derives_normal_and_combat_sources() {
        let action = LegalAction::RemoveMagicalSeal {
            row: 3,
            mana_color: mk_types::enums::ManaColor::Red,
        };
        assert_eq!(
            derive_source_str(&action, &base_state(false), 0),
            crate::vocab::SOURCE_NORMAL_REMOVE_MAGICAL_SEAL
        );
        assert_eq!(
            derive_source_str(&action, &base_state(true), 0),
            crate::vocab::SOURCE_COMBAT_REMOVE_MAGICAL_SEAL
        );
    }
}
