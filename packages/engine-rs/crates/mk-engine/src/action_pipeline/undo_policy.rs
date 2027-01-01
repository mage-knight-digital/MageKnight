//! Exhaustive undo policy classification and error-safe transactions for `action_pipeline`.
//!
//! Every `LegalAction` variant is classified at the pipeline boundary without a
//! catch-all arm so newly added actions must declare their undo semantics to compile:
//! - `Save`: pushes a speculative snapshot before dispatch and rolls it back if
//!   dispatch returns `Err`. Dynamic hidden-info or RNG handlers may still escalate
//!   to `undo_stack.set_checkpoint()` during execution.
//! - `Checkpoint`: defers `undo_stack.set_checkpoint()` until dispatch returns `Ok`,
//!   so rejected actions never corrupt undo history.
//! - `NoOp`: leaves the undo stack untouched (e.g. mid-sequence `SubsetSelect`
//!   toggles; auto-confirm may still escalate dynamically).
//! - `Restore`: handled by `LegalAction::Undo`.

use mk_types::enums::{CombatContext, CombatPhase};
use mk_types::legal_action::LegalAction;
use mk_types::pending::{ActivePending, SubsetSelectionKind};
use mk_types::state::GameState;

use crate::undo::UndoStack;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum UndoPolicy {
    Save,
    Checkpoint,
    NoOp,
    Restore,
}

pub(super) enum UndoTransaction {
    SpeculativeSave { saved_depth: usize },
    DeferredCheckpoint,
    None,
}

impl UndoPolicy {
    /// Exhaustively classify the undo behavior for `action`.
    ///
    /// Any non-`Undo` action executed by a non-active player (`is_cross_player`)
    /// is promoted to `Checkpoint` so the active player cannot undo past a
    /// cross-player state change, while rejected cross-player actions leave the
    /// active player's undo stack intact.
    pub(super) fn classify(
        state: &GameState,
        player_idx: usize,
        action: &LegalAction,
        is_cross_player: bool,
    ) -> Self {
        let base = match action {
            LegalAction::Undo => return Self::Restore,

            // Lazy creation saves; auto-confirming DiscardCardsForAttack saves;
            // intermediate toggles only mutate selection indices.
            LegalAction::SubsetSelect { .. } => {
                match &state.players[player_idx].pending.active {
                    None => Self::Save,
                    Some(ActivePending::SubsetSelection(ss))
                        if matches!(ss.kind, SubsetSelectionKind::DiscardCardsForAttack { .. })
                            && ss.selected.len() + 1 >= ss.max_selections =>
                    {
                        Self::Save
                    }
                    _ => Self::NoOp,
                }
            }

            // AttackTargets, RestWoundDiscard, and DiscardCardsForAttack are reversible;
            // Rethink, MidnightMeditation, and ManaSearch consume RNG.
            LegalAction::SubsetConfirm => {
                let is_reversible_subset = matches!(
                    &state.players[player_idx].pending.active,
                    Some(ActivePending::SubsetSelection(ss))
                        if matches!(
                            ss.kind,
                            SubsetSelectionKind::AttackTargets { .. }
                                | SubsetSelectionKind::RestWoundDiscard { .. }
                                | SubsetSelectionKind::DiscardCardsForAttack { .. }
                        )
                );
                if is_reversible_subset {
                    Self::Save
                } else {
                    Self::Checkpoint
                }
            }

            // Combat completion (Attack phase exit, or early collapse when
            // `CombatState::is_won()` holds) is unconditionally irreversible;
            // earlier phase exits save speculatively (RangedSiege -> Block dynamically
            // escalates to checkpoint if resolve_summons draws a hidden enemy token, and
            // Block escalates if DefeatIfBlocked or zeroed attacks finish the fight).
            LegalAction::EndCombatPhase => {
                if state.pvp_combat.is_some()
                    || state.combat.as_ref().is_some_and(|c| {
                        c.phase == CombatPhase::Attack
                            || (c.phase == CombatPhase::AssignDamage
                                && c.combat_context == CombatContext::GhostlyAttack)
                            || c.is_won()
                    })
                {
                    Self::Checkpoint
                } else {
                    Self::Save
                }
            }
            LegalAction::ResolveAttack => {
                if state.pvp_combat.is_some() {
                    Self::Checkpoint
                } else {
                    Self::Save
                }
            }
            // WHY: Shuffles player.deck with state.rng and deals hidden cards to hand.
            LegalAction::ResolvePityWound { .. } => Self::Checkpoint,
            // WHY: Secret overseer die selection; fighter must never undo out of combat after learning info.
            LegalAction::SelectInteractiveCombatColor { .. } => Self::Checkpoint,

            // WHY: Selecting the settled Source Opening die runs during end-of-turn and
            // immediately grants the skill owner a crystal (cross-player settlement).
            LegalAction::ResolveChoice { .. } => {
                if matches!(
                    state.players[player_idx].pending.active,
                    Some(ActivePending::SourceOpeningDieChoice { .. })
                ) {
                    Self::Checkpoint
                } else {
                    Self::Save
                }
            }

            // Reversible actions (handlers/effect-queue may still call set_checkpoint
            // dynamically when revealing hidden information or consuming RNG).
            LegalAction::PlayCardBasic { .. }
            | LegalAction::PlayCardPowered { .. }
            | LegalAction::PlayCardSideways { .. }
            | LegalAction::Move { .. }
            | LegalAction::UndergroundTravel { .. }
            | LegalAction::ChallengeRampaging { .. }
            | LegalAction::AddRampagingHex { .. }
            | LegalAction::ConfirmRampagingChallenge
            | LegalAction::DeclareBlock { .. }
            | LegalAction::ResolveDiscardForBonus { .. }
            | LegalAction::ResolveDecompose { .. }
            | LegalAction::SpendMoveOnCumbersome { .. }
            | LegalAction::InitiateManaSearch
            | LegalAction::BeginInteraction
            | LegalAction::BeginPeacefulMomentHealing
            | LegalAction::EnterSite
            | LegalAction::AbandonMazeEntry
            | LegalAction::HealUnitAtSite { .. }
            | LegalAction::SpendHealingOnHero
            | LegalAction::SpendHealingOnUnit { .. }
            | LegalAction::DeclinePlunder
            | LegalAction::SkipFreeExplore
            | LegalAction::ResolveGladeWound { .. }
            | LegalAction::RecruitUnit { .. }
            | LegalAction::ActivateUnit { .. }
            | LegalAction::AssignDamageToHero { .. }
            | LegalAction::AssignDamageToUnit { .. }
            | LegalAction::AssignPvpDamageToHero
            | LegalAction::AssignPvpDamageToUnit { .. }
            | LegalAction::StealPvpArtifact { .. }
            | LegalAction::DeclareRest
            | LegalAction::CompleteRest { .. }
            | LegalAction::UseSkill { .. }
            | LegalAction::FlipSkillBack { .. }
            | LegalAction::RotateMasterOfChaosFree
            | LegalAction::ResolveTraining { .. }
            | LegalAction::ResolveBookOfWisdom { .. }
            | LegalAction::ResolveTomeOfAllSpells { .. }
            | LegalAction::ResolveCircletOfProficiency { .. }
            | LegalAction::ResolveMaximalEffect { .. }
            | LegalAction::ResolveMeditation { .. }
            | LegalAction::MeditationDoneSelecting
            | LegalAction::ProposeCooperativeAssault { .. }
            | LegalAction::CancelCooperativeProposal
            | LegalAction::ProposeVolkareCoop { .. }
            | LegalAction::CancelVolkareCoop
            | LegalAction::LearnAdvancedAction { .. }
            | LegalAction::AssignBanner { .. }
            | LegalAction::UseBannerCourage { .. }
            | LegalAction::UseBannerFear { .. }
            | LegalAction::ConvertMoveToAttack { .. }
            | LegalAction::ConvertInfluenceToBlock { .. }
            | LegalAction::ApplyBlockBoost { .. }
            | LegalAction::PayHeroesAssaultInfluence
            | LegalAction::PayThugsDamageInfluence { .. }
            | LegalAction::ResolveHexCostReduction { .. }
            | LegalAction::ResolveTerrainCostReduction { .. }
            | LegalAction::UseFactionToken { .. }
            | LegalAction::DiscardFactionTokenForBonus { .. }
            | LegalAction::RemoveMagicalSeal { .. }
            | LegalAction::EndMovement
            | LegalAction::ActivateMagicalGlade { .. }
            | LegalAction::SealGraveyard { .. }
            | LegalAction::ResolvePursuitMove { .. }
            | LegalAction::ResolveHigherLevelDraft {
                action:
                    mk_types::legal_action::HigherLevelDraftAction::ClaimFreeAdvancedAction { .. }
                    | mk_types::legal_action::HigherLevelDraftAction::BuyAdvancedAction { .. }
                    | mk_types::legal_action::HigherLevelDraftAction::BuyUnit { .. }
                    | mk_types::legal_action::HigherLevelDraftAction::BuySpell { .. }
                    | mk_types::legal_action::HigherLevelDraftAction::BuyArtifact { .. }
                    | mk_types::legal_action::HigherLevelDraftAction::BuyCrystal { .. },
            }
            | LegalAction::ResolveActionUpgrades {
                action: mk_types::legal_action::ActionUpgradesAction::PickAdvancedAction { .. },
            } => Self::Save,

            // Unconditionally irreversible actions (RNG, hidden draws, offer/pool changes,
            // turn boundaries, or cross-player settlement).
            LegalAction::ResolveVolkareAttack { .. }
            | LegalAction::ResolveGhostlyAttack { .. }
            | LegalAction::SelectTactic { .. }
            | LegalAction::RemoveTactic { .. }
            | LegalAction::Explore { .. }
            | LegalAction::SelectSecretSiteHex { .. }
            | LegalAction::ResolveTacticDecision { .. }
            | LegalAction::ActivateTactic
            | LegalAction::EnterMazePath { .. }
            | LegalAction::InteractSite { .. }
            | LegalAction::PlunderSite
            | LegalAction::ChooseLevelUpSkill { .. }
            | LegalAction::ChooseLevelUpAdvancedAction { .. }
            | LegalAction::ResolveCardEndTurnEffect { .. }
            | LegalAction::ResolveBannerProtection { .. }
            | LegalAction::EndTurn
            | LegalAction::ReturnInteractiveSkill { .. }
            | LegalAction::AnnounceEndOfRound
            | LegalAction::ForfeitTurn
            | LegalAction::ResolveSourceOpeningReroll { .. }
            | LegalAction::RespondToCooperativeProposal { .. }
            | LegalAction::RespondToVolkareCoop { .. }
            | LegalAction::DeclineVolkareCoopDefense
            | LegalAction::BuyArtifact
            | LegalAction::BuyCityAdvancedAction { .. }
            | LegalAction::BuyCityAdvancedActionFromDeck
            | LegalAction::BuyLearningAdvancedAction { .. }
            | LegalAction::AddEliteToOffer
            | LegalAction::AddRegularUnitToOffer
            | LegalAction::SelectArtifact { .. }
            | LegalAction::BuySpell { .. }
            | LegalAction::BurnMonastery
            | LegalAction::PerformIncantation
            | LegalAction::PursueStragglers { .. }
            | LegalAction::SelectReward { .. }
            | LegalAction::AltarTribute { .. }
            | LegalAction::ResolveUnitMaintenance { .. }
            | LegalAction::ResolveCrystalRollColor { .. }
            | LegalAction::ForfeitUnitReward
            | LegalAction::DisbandUnitForReward { .. }
            | LegalAction::ResolveControlOverOffers { .. }
            | LegalAction::ResolveHigherLevelDraft {
                action: mk_types::legal_action::HigherLevelDraftAction::Finish,
            }
            | LegalAction::ResolveActionUpgrades {
                action:
                    mk_types::legal_action::ActionUpgradesAction::ThrowAwayCard { .. }
                    | mk_types::legal_action::ActionUpgradesAction::Skip,
            }
            | LegalAction::InitiatePvp { .. }
            | LegalAction::ChoosePvpAttendance { .. }
            | LegalAction::ForcePvpRetreat { .. }
            | LegalAction::ResolveInitialAaDraft { .. }
            | LegalAction::ResolveDraftedAaInsert { .. }
            | LegalAction::PickAuctionHero { .. }
            | LegalAction::BidHeroAuction { .. }
            | LegalAction::PassHeroAuction => Self::Checkpoint,
        };

        if is_cross_player {
            Self::Checkpoint
        } else {
            base
        }
    }

    pub(super) fn begin(self, state: &GameState, undo_stack: &mut UndoStack) -> UndoTransaction {
        match self {
            Self::Save => {
                let saved_depth = undo_stack.depth();
                undo_stack.save(state);
                UndoTransaction::SpeculativeSave { saved_depth }
            }
            Self::Checkpoint => UndoTransaction::DeferredCheckpoint,
            Self::NoOp | Self::Restore => UndoTransaction::None,
        }
    }
}

impl UndoTransaction {
    pub(super) fn finish_ok(self, undo_stack: &mut UndoStack) {
        if matches!(self, Self::DeferredCheckpoint) {
            undo_stack.set_checkpoint();
        }
    }

    pub(super) fn rollback_err(self, undo_stack: &mut UndoStack) {
        if let Self::SpeculativeSave { saved_depth } = self {
            undo_stack.rollback_speculative_save(saved_depth);
        }
    }
}
