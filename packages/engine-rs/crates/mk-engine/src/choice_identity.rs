//! Mapping from displayed pending-option positions to executable action identities.

use mk_types::legal_action::LegalAction;
use mk_types::pending::{
    ActivePending, BookOfWisdomPhase, SubsetSelectionKind, TomeOfAllSpellsPhase,
};
use mk_types::state::PlayerState;

/// Return the action identified by a displayed option, without asserting that
/// the action is currently legal. Filtering remains the legal-action enumerator's
/// responsibility; retaining all positions keeps sparse option indexes stable.
///
/// Tactic transport payloads and pending kinds without indexed display options
/// have no corresponding action identity and return `None`.
pub fn option_action_identity(
    active: &ActivePending,
    player: &PlayerState,
    index: usize,
) -> Option<LegalAction> {
    match active {
        ActivePending::Choice(choice) => {
            (index < choice.options.len()).then_some(LegalAction::ResolveChoice {
                choice_index: index,
            })
        }
        ActivePending::DeepMineChoice { colors } => {
            (index < colors.len()).then_some(LegalAction::ResolveChoice {
                choice_index: index,
            })
        }
        ActivePending::SourceOpeningDieChoice { options, .. } => {
            (index < options.len()).then_some(LegalAction::ResolveChoice {
                choice_index: index,
            })
        }
        ActivePending::UnitAbilityChoice { options, .. } => {
            (index < options.len()).then_some(LegalAction::ResolveChoice {
                choice_index: index,
            })
        }
        ActivePending::SelectCombatEnemy {
            eligible_enemy_ids, ..
        } => (index < eligible_enemy_ids.len()).then_some(LegalAction::ResolveChoice {
            choice_index: index,
        }),
        ActivePending::VolkareAttack(choice) => choice
            .decisions()
            .nth(index)
            .map(|decision| LegalAction::ResolveVolkareAttack { decision }),
        ActivePending::GhostlyAttack(choice) => choice
            .decisions()
            .nth(index)
            .map(|decision| LegalAction::ResolveGhostlyAttack { decision }),
        ActivePending::BannerProtectionChoice => match index {
            0 => Some(LegalAction::ResolveBannerProtection { remove_all: true }),
            1 => Some(LegalAction::ResolveBannerProtection { remove_all: false }),
            _ => None,
        },
        ActivePending::Training(training) => {
            let option_count = match training.phase {
                BookOfWisdomPhase::SelectCard => player.hand.len(),
                BookOfWisdomPhase::SelectFromOffer => training.available_offer_cards.len(),
            };
            (index < option_count).then_some(LegalAction::ResolveTraining {
                selection_index: index,
            })
        }
        ActivePending::BookOfWisdom(book) => {
            let option_count = match book.phase {
                BookOfWisdomPhase::SelectCard => player.hand.len(),
                BookOfWisdomPhase::SelectFromOffer => book.available_offer_cards.len(),
            };
            (index < option_count).then_some(LegalAction::ResolveBookOfWisdom {
                selection_index: index,
            })
        }
        ActivePending::TomeOfAllSpells(tome) => {
            let option_count = match tome.phase {
                TomeOfAllSpellsPhase::SelectCard => player.hand.len(),
                TomeOfAllSpellsPhase::SelectSpell => tome.available_spells.len(),
            };
            (index < option_count).then_some(LegalAction::ResolveTomeOfAllSpells {
                selection_index: index,
            })
        }
        ActivePending::CircletOfProficiency(circlet) => {
            (index < circlet.available_skills.len()).then_some(
                LegalAction::ResolveCircletOfProficiency {
                    selection_index: index,
                },
            )
        }
        ActivePending::SubsetSelection(selection) => match &selection.kind {
            SubsetSelectionKind::ManaSearch {
                rerollable_die_indices,
            } => (index < rerollable_die_indices.len())
                .then_some(LegalAction::SubsetSelect { index }),
            SubsetSelectionKind::Rethink
            | SubsetSelectionKind::MidnightMeditation
            | SubsetSelectionKind::AttackTargets { .. }
            | SubsetSelectionKind::RestWoundDiscard { .. }
            | SubsetSelectionKind::DiscardCardsForAttack { .. } => None,
        },
        ActivePending::TacticDecision(_)
        | ActivePending::DiscardForBonus(_)
        | ActivePending::Decompose(_)
        | ActivePending::MaximalEffect(_)
        | ActivePending::LevelUpReward(_)
        | ActivePending::GladeWoundChoice
        | ActivePending::PityWoundChoice
        | ActivePending::SourceOpeningReroll { .. }
        | ActivePending::Meditation(_)
        | ActivePending::PlunderDecision
        | ActivePending::UnitMaintenance(_)
        | ActivePending::TerrainCostReduction(_)
        | ActivePending::CardEndTurnEffect(_)
        | ActivePending::SiteRewardChoice { .. }
        | ActivePending::ArtifactSelection(_)
        | ActivePending::CrystalRollColorChoice { .. }
        | ActivePending::CrystalChoice { .. }
        | ActivePending::ChallengeRampagingSelection(_)
        | ActivePending::PursuitMoveChoice(_)
        | ActivePending::ControlOverOffers { .. }
        | ActivePending::SelectSecretSiteHex(_)
        | ActivePending::HigherLevelDraft(_)
        | ActivePending::ActionUpgrades(_)
        | ActivePending::FreeExplore { .. }
        | ActivePending::InitialAaDraft
        | ActivePending::DraftedAaDeckInsert => None,
    }
}
