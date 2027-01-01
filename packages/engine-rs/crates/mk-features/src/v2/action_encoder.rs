//! Action encoder v2 — wraps v1's hardened action scalar/ID extraction and
//! resolves exact primary, secondary, and multi-target CSR entity pointers
//! into `StateFeaturesV2.entities` via `EntityIndexMap`.

use mk_data::cards::{get_card_color, CARD_WOUND};
use mk_data::skills::SKILL_KRANG_MASTER_OF_CHAOS;
use mk_engine::choice_description::{
    describe_choice_resolution_semantics, ChoiceResolutionOptionSemantics,
};
use mk_engine::legal_actions::combat::eligible_attack_targets;
use mk_engine::pvp::pvp_opponent_idx;
use mk_types::enums::{CombatPhase, CombatType, GladeWoundChoice};
use mk_types::ids::CardId;
use mk_types::legal_action::{
    ActionUpgradesAction, CardEndTurnDecision, LegalAction, TacticDecisionData,
};
use mk_types::pending::{
    ActivePending, BookOfWisdomPhase, ChoiceResolution, EffectMode, PeacefulMomentOption,
    PendingTacticDecision, SiteReward, SubsetSelectionKind, TomeOfAllSpellsPhase,
    UnitAbilityChoiceOption,
};
use mk_types::state::{GameState, PvpCombatState};

use crate::action_encoder::encode_single_action;
use crate::types::ACTION_SCALAR_DIM;

use super::state_encoder::{encode_state_v2_from_view, redact_hidden_info_for_viewer};
use super::types::{ActionFeaturesV2, EncodedStepV2, EntityIndexMap, OfferKind};

/// Resolved `0..E_i` entity pointers for one `LegalAction` (`-1` when absent).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActionEntityPointers {
    pub primary: i32,
    pub secondary: i32,
    pub targets: Vec<i32>,
}

impl ActionEntityPointers {
    #[inline]
    fn none() -> Self {
        Self {
            primary: -1,
            secondary: -1,
            targets: Vec::new(),
        }
    }

    #[inline]
    fn primary_only(idx: Option<usize>) -> Self {
        Self {
            primary: ptr_or_none(idx),
            secondary: -1,
            targets: Vec::new(),
        }
    }

    #[inline]
    fn paired(primary: Option<usize>, secondary: Option<usize>) -> Self {
        Self {
            primary: ptr_or_none(primary),
            secondary: ptr_or_none(secondary),
            targets: Vec::new(),
        }
    }

    #[inline]
    fn multi(targets: Vec<i32>) -> Self {
        let primary = targets.first().copied().unwrap_or(-1);
        Self {
            primary,
            secondary: -1,
            targets,
        }
    }
}

#[inline]
fn ptr_or_none(idx: Option<usize>) -> i32 {
    idx.and_then(|i| i32::try_from(i).ok()).unwrap_or(-1)
}

#[inline]
fn ptr_some(idx: usize) -> Option<i32> {
    i32::try_from(idx).ok()
}

/// Encode all legal actions into `ActionFeaturesV2` from `player_idx`'s perspective,
/// redacting hidden state before evaluating v1 features and resolving entity pointers.
pub fn encode_actions_v2(
    raw_state: &GameState,
    player_idx: usize,
    actions: &[LegalAction],
    index_map: &EntityIndexMap,
) -> ActionFeaturesV2 {
    let view_cow = redact_hidden_info_for_viewer(raw_state, player_idx);
    encode_actions_v2_from_view(view_cow.as_ref(), player_idx, actions, index_map)
}

pub(crate) fn encode_actions_v2_from_view(
    state: &GameState,
    player_idx: usize,
    actions: &[LegalAction],
    index_map: &EntityIndexMap,
) -> ActionFeaturesV2 {
    let num_actions = actions.len();
    let mut action_ids = Vec::with_capacity(num_actions);
    let mut action_scalars = Vec::with_capacity(num_actions);
    let mut action_target_offsets = Vec::with_capacity(num_actions + 1);
    let mut action_target_ids = Vec::new();
    let mut target_entity_idx = Vec::with_capacity(num_actions);
    let mut secondary_entity_idx = Vec::with_capacity(num_actions);
    let mut target_entity_offsets = Vec::with_capacity(num_actions + 1);
    let mut target_entity_indices = Vec::new();

    action_target_offsets.push(0);
    target_entity_offsets.push(0);

    for action in actions {
        let af = encode_single_action(state, player_idx, action);
        action_ids.push([
            af.action_type_id,
            af.source_id,
            af.card_id,
            af.unit_id,
            af.enemy_id,
            af.skill_id,
        ]);
        let scalars: [f32; ACTION_SCALAR_DIM] = af
            .scalars
            .try_into()
            .expect("encode_single_action always produces ACTION_SCALAR_DIM scalars");
        action_scalars.push(scalars);
        action_target_ids.extend_from_slice(&af.target_enemy_ids);
        action_target_offsets.push(action_target_ids.len() as u32);

        let ptrs = resolve_action_entity_pointers(action, state, player_idx, index_map);
        target_entity_idx.push(ptrs.primary);
        secondary_entity_idx.push(ptrs.secondary);
        target_entity_indices.extend_from_slice(&ptrs.targets);
        target_entity_offsets.push(target_entity_indices.len() as u32);
    }

    ActionFeaturesV2 {
        action_ids,
        action_scalars,
        action_target_offsets,
        action_target_ids,
        target_entity_idx,
        secondary_entity_idx,
        target_entity_offsets,
        target_entity_indices,
    }
}

/// Encode one complete v2 decision step (redacted state + entity-pointed actions).
pub fn encode_step_v2(
    raw_state: &GameState,
    player_idx: usize,
    actions: &[LegalAction],
) -> EncodedStepV2 {
    let view_cow = redact_hidden_info_for_viewer(raw_state, player_idx);
    let view = view_cow.as_ref();
    let (state, index_map) = encode_state_v2_from_view(view, player_idx);
    let actions = encode_actions_v2_from_view(view, player_idx, actions, &index_map);
    EncodedStepV2 { state, actions }
}

/// Exhaustively resolve primary, secondary, and multi-target CSR entity pointers
/// for `action` into `StateFeaturesV2.entities` via `index_map`.
pub fn resolve_action_entity_pointers(
    action: &LegalAction,
    state: &GameState,
    player_idx: usize,
    index_map: &EntityIndexMap,
) -> ActionEntityPointers {
    let player = &state.players[player_idx];

    match action {
        // === Hand cards ===
        LegalAction::PlayCardBasic { hand_index, .. }
        | LegalAction::PlayCardPowered { hand_index, .. }
        | LegalAction::PlayCardSideways { hand_index, .. }
        | LegalAction::ResolveDecompose { hand_index }
        | LegalAction::ResolveMaximalEffect { hand_index } => {
            ActionEntityPointers::primary_only(index_map.hand_by_index.get(*hand_index).copied())
        }
        LegalAction::CompleteRest { discard_hand_index } => {
            ActionEntityPointers::primary_only(
                discard_hand_index.and_then(|idx| index_map.hand_by_index.get(idx).copied()),
            )
        }

        // === Map hexes & frontier ===
        LegalAction::Move { target, .. }
        | LegalAction::UndergroundTravel { target, .. }
        | LegalAction::ResolvePursuitMove { target } => {
            ActionEntityPointers::primary_only(index_map.hex_by_coord.get(target).copied())
        }
        LegalAction::SelectSecretSiteHex { coord }
        | LegalAction::ResolveHexCostReduction { coordinate: coord } => {
            ActionEntityPointers::primary_only(index_map.hex_by_coord.get(coord).copied())
        }
        LegalAction::ChallengeRampaging { hex } | LegalAction::AddRampagingHex { hex } => {
            ActionEntityPointers::primary_only(index_map.hex_by_coord.get(hex).copied())
        }
        LegalAction::ConfirmRampagingChallenge => {
            if let Some(ActivePending::ChallengeRampagingSelection(ref pending)) =
                player.pending.active
            {
                let targets: Vec<i32> = pending
                    .selected_hexes
                    .iter()
                    .filter_map(|hex| index_map.hex_by_coord.get(hex).copied().and_then(ptr_some))
                    .collect();
                ActionEntityPointers::multi(targets)
            } else {
                ActionEntityPointers::none()
            }
        }
        LegalAction::Explore { target_center } => ActionEntityPointers::primary_only(
            index_map.frontier_by_coord.get(target_center).copied(),
        ),
        LegalAction::EnterSite
        | LegalAction::BeginInteraction
        | LegalAction::EnterMazePath { .. }
        | LegalAction::InteractSite { .. }
        | LegalAction::PlunderSite
        | LegalAction::BurnMonastery
        | LegalAction::AltarTribute { .. }
        | LegalAction::SealGraveyard { .. }
        | LegalAction::PerformIncantation
        | LegalAction::PursueStragglers { .. } => {
            ActionEntityPointers::primary_only(current_hex_entity_idx(player.position, index_map))
        }
        LegalAction::ActivateMagicalGlade { replace_player } => ActionEntityPointers::paired(
            current_hex_entity_idx(player.position, index_map),
            replace_player
                .as_ref()
                .and_then(|pid| index_map.other_player_by_id.get(pid.as_str()).copied()),
        ),

        // === Units & banners ===
        LegalAction::ActivateUnit {
            unit_instance_id, ..
        }
        | LegalAction::HealUnitAtSite { unit_instance_id }
        | LegalAction::SpendHealingOnUnit { unit_instance_id }
        | LegalAction::UseBannerCourage { unit_instance_id }
        | LegalAction::PayThugsDamageInfluence { unit_instance_id }
        | LegalAction::ResolveUnitMaintenance {
            unit_instance_id, ..
        } => ActionEntityPointers::primary_only(
            index_map
                .unit_by_instance_id
                .get(unit_instance_id.as_str())
                .copied(),
        ),
        LegalAction::AssignBanner {
            hand_index,
            unit_instance_id,
            ..
        } => ActionEntityPointers::paired(
            index_map.hand_by_index.get(*hand_index).copied(),
            index_map
                .unit_by_instance_id
                .get(unit_instance_id.as_str())
                .copied(),
        ),
        LegalAction::UseBannerFear {
            unit_instance_id,
            enemy_instance_id,
            ..
        } => {
            let unit_ptr = index_map
                .unit_by_instance_id
                .get(unit_instance_id.as_str())
                .copied();
            let target_ptr = if state.combat.is_some() {
                index_map
                    .combat_enemy_by_instance_id
                    .get(enemy_instance_id.as_str())
                    .copied()
            } else if let Some(pvp) = state.pvp_combat.as_deref() {
                pvp_opponent_entity_idx(pvp, state, player_idx, index_map)
            } else {
                None
            };
            ActionEntityPointers::paired(unit_ptr, target_ptr)
        }
        LegalAction::DisbandUnitForReward {
            unit_instance_id,
            reward_unit_id,
        } => {
            let unit_ptr = index_map
                .unit_by_instance_id
                .get(unit_instance_id.as_str())
                .copied();
            let offer_ptr = state
                .offers
                .units
                .iter()
                .position(|u| u == reward_unit_id)
                .and_then(|idx| {
                    index_map
                        .offer_by_kind_and_index
                        .get(&(OfferKind::Unit, idx))
                        .copied()
                });
            ActionEntityPointers::paired(unit_ptr, offer_ptr)
        }

        // === Skills ===
        LegalAction::UseSkill { skill_id } | LegalAction::FlipSkillBack { skill_id } => {
            ActionEntityPointers::primary_only(
                index_map
                    .own_skill_by_id
                    .get(skill_id.as_str())
                    .copied()
                    .or_else(|| index_map.skill_by_id.get(skill_id.as_str()).copied()),
            )
        }
        LegalAction::RotateMasterOfChaosFree => ActionEntityPointers::primary_only(
            index_map
                .own_skill_by_id
                .get(SKILL_KRANG_MASTER_OF_CHAOS)
                .copied(),
        ),
        LegalAction::ReturnInteractiveSkill { skill_id } => {
            let placement = if state.players.len() > 1 {
                state
                    .interactive_skill_center
                    .iter()
                    .find(|p| p.skill_id == *skill_id && p.owner_id != player.id)
                    .or_else(|| {
                        state
                            .interactive_skill_center
                            .iter()
                            .find(|p| p.skill_id == *skill_id)
                    })
            } else {
                state
                    .interactive_skill_center
                    .iter()
                    .find(|p| p.skill_id == *skill_id)
            };
            let idx = placement
                .and_then(|p| {
                    index_map
                        .interactive_skill_by_owner_and_id
                        .get(&(p.owner_id.as_str().to_string(), p.skill_id.as_str().to_string()))
                        .copied()
                })
                .or_else(|| index_map.skill_by_id.get(skill_id.as_str()).copied());
            ActionEntityPointers::primary_only(idx)
        }

        // === Offers ===
        LegalAction::RecruitUnit { offer_index, .. } => ActionEntityPointers::primary_only(
            index_map
                .offer_by_kind_and_index
                .get(&(OfferKind::Unit, *offer_index))
                .copied(),
        ),
        LegalAction::BuySpell { offer_index, .. } => ActionEntityPointers::primary_only(
            index_map
                .offer_by_kind_and_index
                .get(&(OfferKind::Spell, *offer_index))
                .copied(),
        ),
        LegalAction::LearnAdvancedAction { offer_index, .. } => ActionEntityPointers::primary_only(
            index_map
                .offer_by_kind_and_index
                .get(&(OfferKind::MonasteryAdvancedAction, *offer_index))
                .copied(),
        ),
        LegalAction::BuyCityAdvancedAction { offer_index, .. }
        | LegalAction::BuyLearningAdvancedAction { offer_index, .. } => {
            ActionEntityPointers::primary_only(
                index_map
                    .offer_by_kind_and_index
                    .get(&(OfferKind::AdvancedAction, *offer_index))
                    .copied(),
            )
        }
        LegalAction::ChooseLevelUpSkill {
            skill_index,
            from_common_pool,
        } => {
            if *from_common_pool {
                ActionEntityPointers::primary_only(
                    index_map
                        .offer_by_kind_and_index
                        .get(&(OfferKind::CommonSkill, *skill_index))
                        .copied(),
                )
            } else {
                ActionEntityPointers::none()
            }
        }
        LegalAction::ChooseLevelUpAdvancedAction { advanced_action_id } => {
            let idx = state
                .offers
                .advanced_actions
                .iter()
                .position(|aa| aa == advanced_action_id)
                .and_then(|offer_idx| {
                    index_map
                        .offer_by_kind_and_index
                        .get(&(OfferKind::AdvancedAction, offer_idx))
                        .copied()
                });
            ActionEntityPointers::primary_only(idx)
        }
        LegalAction::SelectReward {
            reward_index,
            unit_id,
            ..
        } => {
            let kind = match player.pending.active {
                Some(ActivePending::SiteRewardChoice {
                    reward: SiteReward::Spell { .. },
                    ..
                }) => OfferKind::Spell,
                Some(ActivePending::SiteRewardChoice {
                    reward: SiteReward::AdvancedAction { .. },
                    ..
                }) => OfferKind::AdvancedAction,
                Some(ActivePending::SiteRewardChoice {
                    reward: SiteReward::Unit,
                    ..
                }) => OfferKind::Unit,
                Some(ActivePending::SiteRewardChoice {
                    reward:
                        SiteReward::Artifact { .. }
                        | SiteReward::CrystalRoll { .. }
                        | SiteReward::CrystalChoice { .. }
                        | SiteReward::AllBasicCrystals
                        | SiteReward::Fame { .. }
                        | SiteReward::Compound { .. }
                        | SiteReward::DungeonRoll,
                    ..
                })
                | Some(_)
                | None => {
                    if unit_id.is_some() {
                        OfferKind::Unit
                    } else {
                        OfferKind::Spell
                    }
                }
            };
            ActionEntityPointers::primary_only(
                index_map
                    .offer_by_kind_and_index
                    .get(&(kind, *reward_index))
                    .copied(),
            )
        }
        LegalAction::SelectArtifact { card_id } => {
            let idx = state
                .offers
                .artifacts
                .iter()
                .position(|c| c == card_id)
                .and_then(|offer_idx| {
                    index_map
                        .offer_by_kind_and_index
                        .get(&(OfferKind::Artifact, offer_idx))
                        .copied()
                });
            ActionEntityPointers::primary_only(idx)
        }

        // === Combat enemies ===
        LegalAction::DeclareBlock {
            enemy_instance_id, ..
        }
        | LegalAction::SpendMoveOnCumbersome { enemy_instance_id } => {
            ActionEntityPointers::primary_only(
                index_map
                    .combat_enemy_by_instance_id
                    .get(enemy_instance_id.as_str())
                    .copied(),
            )
        }
        LegalAction::AssignDamageToHero { enemy_index, .. } => ActionEntityPointers::primary_only(
            index_map
                .combat_enemy_by_raw_idx
                .get(*enemy_index)
                .copied()
                .flatten(),
        ),
        LegalAction::AssignDamageToUnit {
            enemy_index,
            unit_instance_id,
            ..
        } => ActionEntityPointers::paired(
            index_map
                .combat_enemy_by_raw_idx
                .get(*enemy_index)
                .copied()
                .flatten(),
            index_map
                .unit_by_instance_id
                .get(unit_instance_id.as_str())
                .copied(),
        ),
        LegalAction::ResolveAttack => {
            let targets: Vec<i32> = state
                .combat
                .as_deref()
                .and_then(|c| c.declared_attack_targets.as_ref())
                .map(|ids| {
                    ids.iter()
                        .filter_map(|iid| {
                            index_map
                                .combat_enemy_by_instance_id
                                .get(iid.as_str())
                                .copied()
                                .and_then(ptr_some)
                        })
                        .collect()
                })
                .unwrap_or_default();
            ActionEntityPointers::multi(targets)
        }

        // === Subset selection ===
        LegalAction::SubsetSelect { index } => {
            resolve_subset_select_pointers(state, player_idx, *index, index_map)
        }
        LegalAction::SubsetConfirm => resolve_subset_confirm_pointers(state, player_idx, index_map),

        // === Pending choices & specialized pending actions ===
        LegalAction::ResolveChoice { choice_index } => {
            resolve_choice_pointers(state, player_idx, *choice_index, index_map)
        }
        LegalAction::ResolveTacticDecision { data } => match data {
            TacticDecisionData::Preparation { deck_card_index } => {
                let idx = match &player.pending.active {
                    Some(ActivePending::TacticDecision(PendingTacticDecision::Preparation {
                        deck_snapshot,
                    })) => deck_snapshot
                        .get(*deck_card_index)
                        .and_then(|cid| index_map.deck_by_card_id.get(cid.as_str()).copied()),
                    _ => None,
                };
                ActionEntityPointers::primary_only(idx)
            }
            TacticDecisionData::ManaSteal { .. }
            | TacticDecisionData::SparingPowerStash
            | TacticDecisionData::SparingPowerTake
            | TacticDecisionData::LongNightActivate
            | TacticDecisionData::LongNightSkip => ActionEntityPointers::none(),
        },
        LegalAction::ResolveGladeWound { choice } => match choice {
            GladeWoundChoice::Hand => {
                let hand_idx = player
                    .hand
                    .iter()
                    .position(|c| c.as_str() == CARD_WOUND)
                    .and_then(|i| index_map.hand_by_index.get(i).copied());
                ActionEntityPointers::primary_only(hand_idx)
            }
            GladeWoundChoice::Discard => ActionEntityPointers::primary_only(
                index_map.discard_by_card_id.get(CARD_WOUND).copied(),
            ),
            GladeWoundChoice::Skip => ActionEntityPointers::none(),
        },
        LegalAction::ResolvePityWound { remove_wound } => {
            if *remove_wound {
                ActionEntityPointers::primary_only(
                    index_map.deck_by_card_id.get(CARD_WOUND).copied(),
                )
            } else {
                ActionEntityPointers::none()
            }
        }
        LegalAction::ResolveTraining { selection_index } => {
            if let Some(ActivePending::Training(ref tr)) = player.pending.active {
                match tr.phase {
                    BookOfWisdomPhase::SelectCard => ActionEntityPointers::primary_only(
                        index_map.hand_by_index.get(*selection_index).copied(),
                    ),
                    BookOfWisdomPhase::SelectFromOffer => {
                        let idx = tr
                            .available_offer_cards
                            .get(*selection_index)
                            .and_then(|cid| {
                                find_offer_card_idx(
                                    &state.offers.advanced_actions,
                                    cid,
                                    OfferKind::AdvancedAction,
                                    index_map,
                                )
                            });
                        ActionEntityPointers::primary_only(idx)
                    }
                }
            } else {
                ActionEntityPointers::none()
            }
        }
        LegalAction::ResolveBookOfWisdom { selection_index } => {
            if let Some(ActivePending::BookOfWisdom(ref bow)) = player.pending.active {
                match bow.phase {
                    BookOfWisdomPhase::SelectCard => ActionEntityPointers::primary_only(
                        index_map.hand_by_index.get(*selection_index).copied(),
                    ),
                    BookOfWisdomPhase::SelectFromOffer => {
                        let idx = bow.available_offer_cards.get(*selection_index).and_then(
                            |cid| match bow.mode {
                                EffectMode::Basic => find_offer_card_idx(
                                    &state.offers.advanced_actions,
                                    cid,
                                    OfferKind::AdvancedAction,
                                    index_map,
                                ),
                                EffectMode::Powered => find_offer_card_idx(
                                    &state.offers.spells,
                                    cid,
                                    OfferKind::Spell,
                                    index_map,
                                ),
                            },
                        );
                        ActionEntityPointers::primary_only(idx)
                    }
                }
            } else {
                ActionEntityPointers::none()
            }
        }
        LegalAction::ResolveTomeOfAllSpells { selection_index } => {
            if let Some(ActivePending::TomeOfAllSpells(ref tome)) = player.pending.active {
                match tome.phase {
                    TomeOfAllSpellsPhase::SelectCard => ActionEntityPointers::primary_only(
                        index_map.hand_by_index.get(*selection_index).copied(),
                    ),
                    TomeOfAllSpellsPhase::SelectSpell => {
                        let idx = tome.available_spells.get(*selection_index).and_then(|cid| {
                            find_offer_card_idx(
                                &state.offers.spells,
                                cid,
                                OfferKind::Spell,
                                index_map,
                            )
                        });
                        ActionEntityPointers::primary_only(idx)
                    }
                }
            } else {
                ActionEntityPointers::none()
            }
        }
        LegalAction::ResolveCircletOfProficiency { selection_index } => {
            if let Some(ActivePending::CircletOfProficiency(ref circlet)) = player.pending.active {
                let idx = circlet.available_skills.get(*selection_index).and_then(|sid| {
                    state
                        .offers
                        .common_skills
                        .iter()
                        .position(|s| s == sid)
                        .and_then(|offer_idx| {
                            index_map
                                .offer_by_kind_and_index
                                .get(&(OfferKind::CommonSkill, offer_idx))
                                .copied()
                        })
                        .or_else(|| index_map.own_skill_by_id.get(sid.as_str()).copied())
                        .or_else(|| index_map.skill_by_id.get(sid.as_str()).copied())
                });
                ActionEntityPointers::primary_only(idx)
            } else {
                ActionEntityPointers::none()
            }
        }
        LegalAction::ResolveMeditation {
            selection_index,
            place_on_top,
        } => {
            let cid_opt = if place_on_top.is_some() {
                match &player.pending.active {
                    Some(ActivePending::Meditation(ref med)) => {
                        med.selected_card_ids.get(*selection_index)
                    }
                    _ => None,
                }
            } else {
                player.discard.get(*selection_index)
            };
            ActionEntityPointers::primary_only(
                cid_opt.and_then(|cid| index_map.discard_by_card_id.get(cid.as_str()).copied()),
            )
        }
        LegalAction::ResolveCardEndTurnEffect { decision } => match decision {
            CardEndTurnDecision::SelectDiscard {
                discard_index: Some(idx),
            } => ActionEntityPointers::primary_only(
                player
                    .discard
                    .get(*idx)
                    .and_then(|cid| index_map.discard_by_card_id.get(cid.as_str()).copied()),
            ),
            CardEndTurnDecision::Accept
            | CardEndTurnDecision::Skip
            | CardEndTurnDecision::SelectDiscard {
                discard_index: None,
            } => ActionEntityPointers::none(),
        },
        LegalAction::ResolveActionUpgrades { action: upgrade } => match upgrade {
            ActionUpgradesAction::ThrowAwayCard { card_index } => {
                let idx = if let Some(ActivePending::ActionUpgrades(ref pending)) =
                    player.pending.active
                {
                    pending
                        .throwable_cards
                        .get(*card_index)
                        .and_then(|cid| resolve_owned_card_in_pools(player, cid, index_map))
                } else {
                    None
                };
                ActionEntityPointers::primary_only(idx)
            }
            ActionUpgradesAction::PickAdvancedAction { .. } | ActionUpgradesAction::Skip => {
                ActionEntityPointers::none()
            }
        },

        // === Faction tokens ===
        LegalAction::UseFactionToken { token_id }
        | LegalAction::DiscardFactionTokenForBonus { token_id, .. } => {
            let idx = player
                .faction_tokens
                .iter()
                .position(|ft| ft.token_id == *token_id)
                .and_then(|pos| index_map.faction_token_by_index.get(pos).copied());
            ActionEntityPointers::primary_only(idx)
        }

        // === Cooperative & PvP / OtherPlayer ===
        LegalAction::ProposeCooperativeAssault {
            hex_coord,
            invited_player_idxs,
            ..
        } => {
            let hex_ptr = index_map.hex_by_coord.get(hex_coord).copied();
            let invited: Vec<i32> = invited_player_idxs
                .iter()
                .filter_map(|&p_idx| {
                    state
                        .players
                        .get(p_idx)
                        .and_then(|p| index_map.other_player_by_id.get(p.id.as_str()).copied())
                        .and_then(ptr_some)
                })
                .collect();
            let secondary = invited.first().copied().unwrap_or(-1);
            ActionEntityPointers {
                primary: ptr_or_none(hex_ptr),
                secondary,
                targets: invited,
            }
        }
        LegalAction::ProposeVolkareCoop {
            invited_player_idxs,
            ..
        } => {
            let volkare_coord = state
                .pending_volkare_coop
                .as_ref()
                .map(|c| c.volkare_coord)
                .or_else(|| state.volkare.as_ref().and_then(|v| v.position));
            let hex_ptr = volkare_coord.and_then(|c| index_map.hex_by_coord.get(&c).copied());
            let invited: Vec<i32> = invited_player_idxs
                .iter()
                .filter_map(|&p_idx| {
                    state
                        .players
                        .get(p_idx)
                        .and_then(|p| index_map.other_player_by_id.get(p.id.as_str()).copied())
                        .and_then(ptr_some)
                })
                .collect();
            let secondary = invited.first().copied().unwrap_or(-1);
            ActionEntityPointers {
                primary: ptr_or_none(hex_ptr),
                secondary,
                targets: invited,
            }
        }
        LegalAction::InitiatePvp { target_player_id } => ActionEntityPointers::primary_only(
            index_map
                .other_player_by_id
                .get(target_player_id.as_str())
                .copied(),
        ),
        LegalAction::ChoosePvpAttendance { .. }
        | LegalAction::AssignPvpDamageToHero
        | LegalAction::AssignPvpDamageToUnit { .. }
        | LegalAction::StealPvpArtifact { .. } => ActionEntityPointers::primary_only(
            state
                .pvp_combat
                .as_deref()
                .and_then(|pvp| pvp_opponent_entity_idx(pvp, state, player_idx, index_map)),
        ),
        LegalAction::ForcePvpRetreat { destination, .. } => ActionEntityPointers::paired(
            index_map.hex_by_coord.get(destination).copied(),
            state
                .pvp_combat
                .as_deref()
                .and_then(|pvp| pvp_opponent_entity_idx(pvp, state, player_idx, index_map)),
        ),

        // === Global / non-entity actions ===
        LegalAction::SelectTactic { .. }
        | LegalAction::RemoveTactic { .. }
        | LegalAction::ResolveDiscardForBonus { .. }
        | LegalAction::ActivateTactic
        | LegalAction::InitiateManaSearch
        | LegalAction::BeginPeacefulMomentHealing
        | LegalAction::AbandonMazeEntry
        | LegalAction::DeclinePlunder
        | LegalAction::SkipFreeExplore
        | LegalAction::ResolveBannerProtection { .. }
        | LegalAction::EndTurn
        | LegalAction::DeclareRest
        | LegalAction::ResolveSourceOpeningReroll { .. }
        | LegalAction::MeditationDoneSelecting
        | LegalAction::EndCombatPhase
        | LegalAction::AnnounceEndOfRound
        | LegalAction::RespondToCooperativeProposal { .. }
        | LegalAction::CancelCooperativeProposal
        | LegalAction::RespondToVolkareCoop { .. }
        | LegalAction::CancelVolkareCoop
        | LegalAction::DeclineVolkareCoopDefense
        | LegalAction::BuyArtifact
        | LegalAction::BuyCityAdvancedActionFromDeck
        | LegalAction::AddEliteToOffer
        | LegalAction::AddRegularUnitToOffer
        | LegalAction::ConvertMoveToAttack { .. }
        | LegalAction::ConvertInfluenceToBlock { .. }
        | LegalAction::ApplyBlockBoost { .. }
        | LegalAction::PayHeroesAssaultInfluence
        | LegalAction::ResolveTerrainCostReduction { .. }
        | LegalAction::ResolveCrystalRollColor { .. }
        | LegalAction::ForfeitUnitReward
        | LegalAction::ForfeitTurn
        | LegalAction::EndMovement
        | LegalAction::ResolveVolkareAttack { .. }
        | LegalAction::ResolveGhostlyAttack { .. }
        | LegalAction::ResolveControlOverOffers { .. }
        | LegalAction::ResolveHigherLevelDraft { .. }
        | LegalAction::ResolveInitialAaDraft { .. }
        | LegalAction::ResolveDraftedAaInsert { .. }
        | LegalAction::PickAuctionHero { .. }
        | LegalAction::BidHeroAuction { .. }
        | LegalAction::PassHeroAuction
        | LegalAction::SelectInteractiveCombatColor { .. }
        | LegalAction::RemoveMagicalSeal { .. }
        | LegalAction::Undo => ActionEntityPointers::none(),
    }
}

fn current_hex_entity_idx(
    pos_opt: Option<mk_types::hex::HexCoord>,
    index_map: &EntityIndexMap,
) -> Option<usize> {
    pos_opt.and_then(|pos| index_map.hex_by_coord.get(&pos).copied())
}

fn find_offer_card_idx(
    offer: &[CardId],
    target: &CardId,
    kind: OfferKind,
    index_map: &EntityIndexMap,
) -> Option<usize> {
    offer.iter().position(|c| c == target).and_then(|idx| {
        index_map
            .offer_by_kind_and_index
            .get(&(kind, idx))
            .copied()
    })
}

fn resolve_owned_card_in_pools(
    player: &mk_types::state::PlayerState,
    card_id: &CardId,
    index_map: &EntityIndexMap,
) -> Option<usize> {
    if let Some(hand_pos) = player.hand.iter().position(|c| c == card_id) {
        if let Some(&idx) = index_map.hand_by_index.get(hand_pos) {
            return Some(idx);
        }
    }
    if let Some(pa_pos) = player.play_area.iter().position(|c| c == card_id) {
        if let Some(&idx) = index_map.play_area_by_index.get(pa_pos) {
            return Some(idx);
        }
    }
    if let Some(&idx) = index_map.discard_by_card_id.get(card_id.as_str()) {
        return Some(idx);
    }
    index_map.deck_by_card_id.get(card_id.as_str()).copied()
}

fn pvp_opponent_entity_idx(
    pvp: &PvpCombatState,
    state: &GameState,
    player_idx: usize,
    index_map: &EntityIndexMap,
) -> Option<usize> {
    pvp_opponent_idx(pvp, player_idx)
        .and_then(|opp_idx| state.players.get(opp_idx))
        .and_then(|opp| index_map.other_player_by_id.get(opp.id.as_str()).copied())
}

fn resolve_subset_select_pointers(
    state: &GameState,
    player_idx: usize,
    index: usize,
    index_map: &EntityIndexMap,
) -> ActionEntityPointers {
    let player = &state.players[player_idx];
    if let Some(ActivePending::SubsetSelection(ref ss)) = player.pending.active {
        match &ss.kind {
            SubsetSelectionKind::AttackTargets {
                eligible_instance_ids,
                ..
            } => {
                let idx = eligible_instance_ids.get(index).and_then(|iid| {
                    index_map
                        .combat_enemy_by_instance_id
                        .get(iid.as_str())
                        .copied()
                });
                ActionEntityPointers::primary_only(idx)
            }
            SubsetSelectionKind::Rethink | SubsetSelectionKind::MidnightMeditation => {
                ActionEntityPointers::primary_only(index_map.hand_by_index.get(index).copied())
            }
            SubsetSelectionKind::RestWoundDiscard {
                wound_hand_indices: hand_indices,
            }
            | SubsetSelectionKind::DiscardCardsForAttack {
                eligible_hand_indices: hand_indices,
                ..
            } => {
                let idx = hand_indices
                    .get(index)
                    .and_then(|&hand_idx| index_map.hand_by_index.get(hand_idx).copied());
                ActionEntityPointers::primary_only(idx)
            }
            SubsetSelectionKind::ManaSearch { .. } => ActionEntityPointers::none(),
        }
    } else if let Some(combat) = state.combat.as_deref() {
        let attack_type = match combat.phase {
            CombatPhase::RangedSiege => CombatType::Siege,
            _ => CombatType::Melee,
        };
        let eligible = eligible_attack_targets(
            combat,
            attack_type,
            &state.active_modifiers,
            Some(player.id.as_str()),
        );
        let idx = eligible.get(index).and_then(|iid| {
            index_map
                .combat_enemy_by_instance_id
                .get(iid.as_str())
                .copied()
        });
        ActionEntityPointers::primary_only(idx)
    } else {
        ActionEntityPointers::none()
    }
}

fn resolve_subset_confirm_pointers(
    state: &GameState,
    player_idx: usize,
    index_map: &EntityIndexMap,
) -> ActionEntityPointers {
    let player = &state.players[player_idx];
    let Some(ActivePending::SubsetSelection(ref ss)) = player.pending.active else {
        return ActionEntityPointers::none();
    };
    match &ss.kind {
        SubsetSelectionKind::AttackTargets {
            eligible_instance_ids,
            ..
        } => {
            let targets: Vec<i32> = ss
                .selected
                .iter()
                .filter_map(|&sel_idx| {
                    eligible_instance_ids.get(sel_idx).and_then(|iid| {
                        index_map
                            .combat_enemy_by_instance_id
                            .get(iid.as_str())
                            .copied()
                            .and_then(ptr_some)
                    })
                })
                .collect();
            ActionEntityPointers::multi(targets)
        }
        SubsetSelectionKind::Rethink | SubsetSelectionKind::MidnightMeditation => {
            let targets: Vec<i32> = ss
                .selected
                .iter()
                .filter_map(|&hand_idx| {
                    index_map
                        .hand_by_index
                        .get(hand_idx)
                        .copied()
                        .and_then(ptr_some)
                })
                .collect();
            ActionEntityPointers::multi(targets)
        }
        SubsetSelectionKind::RestWoundDiscard {
            wound_hand_indices: hand_indices,
        }
        | SubsetSelectionKind::DiscardCardsForAttack {
            eligible_hand_indices: hand_indices,
            ..
        } => {
            let targets: Vec<i32> = ss
                .selected
                .iter()
                .filter_map(|&sel_idx| {
                    hand_indices
                        .get(sel_idx)
                        .and_then(|&hand_idx| index_map.hand_by_index.get(hand_idx).copied())
                        .and_then(ptr_some)
                })
                .collect();
            ActionEntityPointers::multi(targets)
        }
        SubsetSelectionKind::ManaSearch { .. } => ActionEntityPointers::none(),
    }
}

fn resolve_choice_pointers(
    state: &GameState,
    player_idx: usize,
    choice_index: usize,
    index_map: &EntityIndexMap,
) -> ActionEntityPointers {
    let player = &state.players[player_idx];
    let Some(ref active) = player.pending.active else {
        return ActionEntityPointers::none();
    };

    match active {
        ActivePending::Choice(ref choice) => {
            resolve_choice_resolution_pointers(state, player_idx, &choice.resolution, choice_index, index_map)
        }
        ActivePending::UnitAbilityChoice {
            unit_instance_id,
            options,
            ..
        } => {
            let unit_ptr = index_map
                .unit_by_instance_id
                .get(unit_instance_id.as_str())
                .copied();
            match options.get(choice_index) {
                Some(UnitAbilityChoiceOption::ScoutPeekHex { coord, .. }) => {
                    ActionEntityPointers::paired(
                        index_map.hex_by_coord.get(coord).copied(),
                        unit_ptr,
                    )
                }
                Some(
                    UnitAbilityChoiceOption::GainMove { .. }
                    | UnitAbilityChoiceOption::GainInfluence { .. }
                    | UnitAbilityChoiceOption::GainAttack { .. }
                    | UnitAbilityChoiceOption::GainBlock { .. }
                    | UnitAbilityChoiceOption::GainManaToken { .. }
                    | UnitAbilityChoiceOption::GainColdFireAttack { .. }
                    | UnitAbilityChoiceOption::GainColdFireBlock { .. }
                    | UnitAbilityChoiceOption::TransformAttacksToColdFire
                    | UnitAbilityChoiceOption::AddSiegeToAllAttacks
                    | UnitAbilityChoiceOption::ScoutPeekPile { .. },
                )
                | None => ActionEntityPointers::primary_only(unit_ptr),
            }
        }
        ActivePending::SelectCombatEnemy {
            unit_instance_id,
            eligible_enemy_ids,
            ..
        } => {
            let target_ptr = eligible_enemy_ids.get(choice_index).and_then(|id| {
                index_map
                    .combat_enemy_by_instance_id
                    .get(id.as_str())
                    .copied()
                    .or_else(|| {
                        state
                            .pvp_combat
                            .as_deref()
                            .and_then(|pvp| pvp_opponent_entity_idx(pvp, state, player_idx, index_map))
                    })
            });
            let unit_ptr = unit_instance_id
                .as_ref()
                .and_then(|uid| index_map.unit_by_instance_id.get(uid.as_str()).copied());
            ActionEntityPointers::paired(target_ptr, unit_ptr)
        }
        ActivePending::DeepMineChoice { .. }
        | ActivePending::SourceOpeningDieChoice { .. }
        | ActivePending::DiscardForBonus(_)
        | ActivePending::Decompose(_)
        | ActivePending::MaximalEffect(_)
        | ActivePending::BookOfWisdom(_)
        | ActivePending::Training(_)
        | ActivePending::TacticDecision(_)
        | ActivePending::LevelUpReward(_)
        | ActivePending::GladeWoundChoice
        | ActivePending::PityWoundChoice
        | ActivePending::BannerProtectionChoice
        | ActivePending::SourceOpeningReroll { .. }
        | ActivePending::Meditation(_)
        | ActivePending::VolkareAttack(_)
        | ActivePending::GhostlyAttack(_)
        | ActivePending::PlunderDecision
        | ActivePending::UnitMaintenance(_)
        | ActivePending::TerrainCostReduction(_)
        | ActivePending::CardEndTurnEffect(_)
        | ActivePending::SubsetSelection(_)
        | ActivePending::SiteRewardChoice { .. }
        | ActivePending::TomeOfAllSpells(_)
        | ActivePending::CircletOfProficiency(_)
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
        | ActivePending::DraftedAaDeckInsert => ActionEntityPointers::none(),
    }
}

fn resolve_choice_resolution_pointers(
    state: &GameState,
    player_idx: usize,
    resolution: &ChoiceResolution,
    choice_index: usize,
    index_map: &EntityIndexMap,
) -> ActionEntityPointers {
    let player = &state.players[player_idx];

    match resolution {
        // === Hand card targets ===
        ChoiceResolution::DiscardThenContinue {
            eligible_indices, ..
        }
        | ChoiceResolution::BoostTarget {
            eligible_hand_indices: eligible_indices,
        }
        | ChoiceResolution::MagicTalentDiscardSelect {
            eligible_hand_indices: eligible_indices,
        }
        | ChoiceResolution::MindReadRivalDiscard {
            eligible_hand_indices: eligible_indices,
            ..
        } => {
            let idx = eligible_indices
                .get(choice_index)
                .and_then(|&hand_idx| index_map.hand_by_index.get(hand_idx).copied());
            ActionEntityPointers::primary_only(idx)
        }
        ChoiceResolution::ShapeshiftCardSelect { options } => {
            let idx = options
                .get(choice_index)
                .and_then(|opt| index_map.hand_by_index.get(opt.hand_index).copied());
            ActionEntityPointers::primary_only(idx)
        }
        ChoiceResolution::ShapeshiftTypeSelect { hand_index, .. } => {
            ActionEntityPointers::primary_only(index_map.hand_by_index.get(*hand_index).copied())
        }
        ChoiceResolution::InvocationDiscard { options } => {
            let idx = options.get(choice_index).and_then(|opt| {
                player
                    .hand
                    .iter()
                    .position(|c| *c == opt.card_id)
                    .and_then(|hand_idx| index_map.hand_by_index.get(hand_idx).copied())
            });
            ActionEntityPointers::primary_only(idx)
        }
        ChoiceResolution::DiscardForCrystalSelect {
            eligible_card_ids,
            optional,
            ..
        } => {
            if *optional && choice_index == 0 {
                ActionEntityPointers::none()
            } else {
                let offset = usize::from(*optional);
                let idx = eligible_card_ids
                    .get(choice_index.saturating_sub(offset))
                    .and_then(|cid| {
                        player
                            .hand
                            .iter()
                            .position(|c| c == cid)
                            .and_then(|hand_idx| index_map.hand_by_index.get(hand_idx).copied())
                    });
                ActionEntityPointers::primary_only(idx)
            }
        }

        // === Unit targets ===
        ChoiceResolution::ReadyUnitTarget {
            eligible_unit_indices,
        }
        | ChoiceResolution::HealUnitTarget {
            eligible_unit_indices,
        }
        | ChoiceResolution::EnergyFlowTarget {
            eligible_unit_indices,
            ..
        }
        | ChoiceResolution::SelectUnitModifier {
            eligible_unit_indices,
        }
        | ChoiceResolution::FreeRecruitDisband {
            eligible_unit_indices,
        } => ActionEntityPointers::primary_only(unit_ptr_by_player_idx(
            player,
            eligible_unit_indices.get(choice_index).copied(),
            index_map,
        )),
        ChoiceResolution::BannerOfCommandAssign {
            eligible_unit_instance_ids,
        } => ActionEntityPointers::primary_only(
            eligible_unit_instance_ids
                .get(choice_index)
                .and_then(|iid| index_map.unit_by_instance_id.get(iid.as_str()).copied()),
        ),
        ChoiceResolution::EnergyFlowSpendRivalUnit {
            rival_player_id, ..
        } => {
            if choice_index == 0 {
                ActionEntityPointers::none()
            } else {
                ActionEntityPointers::primary_only(
                    index_map
                        .other_player_by_id
                        .get(rival_player_id.as_str())
                        .copied(),
                )
            }
        }
        ChoiceResolution::ReadyUnitsBudgetSelect {
            eligible_unit_indices,
            ..
        }
        | ChoiceResolution::ReadyUnitsForInfluenceSelect {
            eligible_unit_indices,
            ..
        } => {
            if choice_index == 0 {
                ActionEntityPointers::none()
            } else {
                ActionEntityPointers::primary_only(unit_ptr_by_player_idx(
                    player,
                    eligible_unit_indices.get(choice_index - 1).copied(),
                    index_map,
                ))
            }
        }
        ChoiceResolution::PeacefulMomentConversion { option_map, .. } => {
            match option_map.get(choice_index) {
                Some(
                    PeacefulMomentOption::RefreshUnit { unit_index }
                    | PeacefulMomentOption::HealUnit { unit_index },
                ) => ActionEntityPointers::primary_only(unit_ptr_by_player_idx(
                    player,
                    Some(*unit_index),
                    index_map,
                )),
                Some(PeacefulMomentOption::Done | PeacefulMomentOption::HealWound) | None => {
                    ActionEntityPointers::none()
                }
            }
        }
        ChoiceResolution::MazeUnitSelect {
            hex_coord,
            eligible_unit_indices,
            ..
        } => {
            let hex_idx = index_map.hex_by_coord.get(hex_coord).copied();
            match eligible_unit_indices.get(choice_index).copied().flatten() {
                Some(unit_idx) => ActionEntityPointers::paired(
                    unit_ptr_by_player_idx(player, Some(unit_idx), index_map),
                    hex_idx,
                ),
                None => ActionEntityPointers::paired(None, hex_idx),
            }
        }

        // === Offer targets ===
        ChoiceResolution::CallToArmsUnitSelect {
            eligible_unit_indices,
        }
        | ChoiceResolution::FreeRecruitTarget {
            eligible_unit_indices,
        } => {
            let idx = eligible_unit_indices
                .get(choice_index)
                .and_then(|&offer_idx| {
                    index_map
                        .offer_by_kind_and_index
                        .get(&(OfferKind::Unit, offer_idx))
                        .copied()
                });
            ActionEntityPointers::primary_only(idx)
        }
        ChoiceResolution::CallToArmsAbilitySelect { unit_id, .. } => {
            let idx = state
                .offers
                .units
                .iter()
                .position(|u| u == unit_id)
                .and_then(|offer_idx| {
                    index_map
                        .offer_by_kind_and_index
                        .get(&(OfferKind::Unit, offer_idx))
                        .copied()
                });
            ActionEntityPointers::primary_only(idx)
        }
        ChoiceResolution::BloodBasicAaSelect { color } => {
            let idx = state
                .offers
                .advanced_actions
                .iter()
                .enumerate()
                .filter(|(_, cid)| get_card_color(cid.as_str()) == Some(*color))
                .nth(choice_index)
                .and_then(|(offer_idx, _)| {
                    index_map
                        .offer_by_kind_and_index
                        .get(&(OfferKind::AdvancedAction, offer_idx))
                        .copied()
                });
            ActionEntityPointers::primary_only(idx)
        }
        ChoiceResolution::BloodPoweredAaSelect => ActionEntityPointers::primary_only(
            index_map
                .offer_by_kind_and_index
                .get(&(OfferKind::AdvancedAction, choice_index))
                .copied(),
        ),
        ChoiceResolution::MagicTalentSpellSelect { spell_entries } => {
            let idx = spell_entries.get(choice_index).and_then(|entry| {
                index_map
                    .offer_by_kind_and_index
                    .get(&(OfferKind::Spell, entry.offer_index))
                    .copied()
            });
            ActionEntityPointers::primary_only(idx)
        }
        ChoiceResolution::MagicTalentGainSelect { gain_entries } => {
            let idx = gain_entries.get(choice_index).and_then(|&(offer_idx, ..)| {
                index_map
                    .offer_by_kind_and_index
                    .get(&(OfferKind::Spell, offer_idx))
                    .copied()
            });
            ActionEntityPointers::primary_only(idx)
        }
        ChoiceResolution::SpellForgeCrystal { spell_entries, .. } => {
            let idx = spell_entries
                .get(choice_index)
                .and_then(|&(offer_idx, _)| {
                    index_map
                        .offer_by_kind_and_index
                        .get(&(OfferKind::Spell, offer_idx))
                        .copied()
                });
            ActionEntityPointers::primary_only(idx)
        }
        ChoiceResolution::TomeOfRelearningTakeSkill {
            offer_skill_ids, ..
        } => {
            let idx = offer_skill_ids.get(choice_index).and_then(|sid| {
                state
                    .offers
                    .common_skills
                    .iter()
                    .position(|s| s == sid)
                    .and_then(|offer_idx| {
                        index_map
                            .offer_by_kind_and_index
                            .get(&(OfferKind::CommonSkill, offer_idx))
                            .copied()
                    })
            });
            ActionEntityPointers::primary_only(idx)
        }

        // === Skill targets ===
        ChoiceResolution::TomeOfRelearningGiveSkill { eligible_skill_ids } => {
            let idx = eligible_skill_ids
                .get(choice_index)
                .and_then(|sid| index_map.own_skill_by_id.get(sid.as_str()).copied());
            ActionEntityPointers::primary_only(idx)
        }

        // === Combat enemy targets ===
        ChoiceResolution::DuelingTarget { eligible_enemy_ids }
        | ChoiceResolution::CurseTarget { eligible_enemy_ids }
        | ChoiceResolution::KnowYourPreyTarget { eligible_enemy_ids }
        | ChoiceResolution::NaturesVengeanceTarget {
            eligible_enemy_ids, ..
        }
        | ChoiceResolution::WolfsHowlArmorTarget { eligible_enemy_ids }
        | ChoiceResolution::WolfsHowlAttackTarget { eligible_enemy_ids }
        | ChoiceResolution::PossessEnemyTarget { eligible_enemy_ids } => {
            let idx = eligible_enemy_ids.get(choice_index).and_then(|id| {
                index_map
                    .combat_enemy_by_instance_id
                    .get(id.as_str())
                    .copied()
            });
            ActionEntityPointers::primary_only(idx)
        }
        ChoiceResolution::WingsOfNightTarget {
            eligible_enemy_ids,
            targets_so_far,
        }
        | ChoiceResolution::BannerOfFearTarget {
            eligible_enemy_ids,
            targets_so_far,
            ..
        } => {
            if *targets_so_far > 0 && choice_index == 0 {
                ActionEntityPointers::none()
            } else {
                let offset = usize::from(*targets_so_far > 0);
                let idx = eligible_enemy_ids
                    .get(choice_index.saturating_sub(offset))
                    .and_then(|id| {
                        index_map
                            .combat_enemy_by_instance_id
                            .get(id.as_str())
                            .copied()
                    });
                ActionEntityPointers::primary_only(idx)
            }
        }
        ChoiceResolution::DodgeAndWeaveAttackTarget { targets, .. } => {
            let idx = targets.get(choice_index).and_then(|(id, _)| {
                index_map
                    .combat_enemy_by_instance_id
                    .get(id.as_str())
                    .copied()
            });
            ActionEntityPointers::primary_only(idx)
        }
        ChoiceResolution::ForkedLightningTarget { .. } => {
            let idx = describe_choice_resolution_semantics(
                resolution,
                choice_index,
                state,
                player_idx,
            )
            .and_then(|sem| match sem {
                ChoiceResolutionOptionSemantics::EnemyTarget { instance_id, .. } => index_map
                    .combat_enemy_by_instance_id
                    .get(instance_id.as_str())
                    .copied(),
                _ => None,
            });
            ActionEntityPointers::primary_only(idx)
        }
        ChoiceResolution::CurseMode {
            enemy_instance_id, ..
        }
        | ChoiceResolution::KnowYourPreyOption {
            enemy_instance_id, ..
        }
        | ChoiceResolution::EnemyAttackIndex {
            enemy_instance_id, ..
        } => ActionEntityPointers::primary_only(
            index_map
                .combat_enemy_by_instance_id
                .get(enemy_instance_id.as_str())
                .copied(),
        ),

        // === Kept enemy tokens (PlayAreaOrModifier) ===
        ChoiceResolution::PuppetMasterSelectToken { token_indices } => {
            let idx = token_indices
                .get(choice_index)
                .and_then(|&tok_idx| index_map.kept_enemy_by_index.get(tok_idx).copied());
            ActionEntityPointers::primary_only(idx)
        }
        ChoiceResolution::PuppetMasterUseMode { token_index, .. } => {
            ActionEntityPointers::primary_only(
                index_map.kept_enemy_by_index.get(*token_index).copied(),
            )
        }

        // === Hex & Frontier targets ===
        ChoiceResolution::FlightDestination { options } => {
            let idx = options
                .get(choice_index)
                .and_then(|opt| index_map.hex_by_coord.get(&opt.coord).copied());
            ActionEntityPointers::primary_only(idx)
        }
        ChoiceResolution::MysticalMapSlot { slots } => {
            let idx = slots
                .get(choice_index)
                .and_then(|coord| index_map.frontier_by_coord.get(coord).copied());
            ActionEntityPointers::primary_only(idx)
        }

        // === PvP OtherPlayer target ===
        ChoiceResolution::PvpBlockEffectTarget { .. } => ActionEntityPointers::primary_only(
            state
                .pvp_combat
                .as_deref()
                .and_then(|pvp| pvp_opponent_entity_idx(pvp, state, player_idx, index_map)),
        ),

        // === Global / non-entity ChoiceResolutions ===
        ChoiceResolution::Standard
        | ChoiceResolution::BorrowedSkill
        | ChoiceResolution::CrystallizeConsume
        | ChoiceResolution::ManaDrawDieSelect { .. }
        | ChoiceResolution::ManaDrawTakeDie { .. }
        | ChoiceResolution::PureMagicConsume { .. }
        | ChoiceResolution::UniversalPowerMana { .. }
        | ChoiceResolution::SecretWaysLake
        | ChoiceResolution::RegenerateMana { .. }
        | ChoiceResolution::PolarizationConvert { .. }
        | ChoiceResolution::PuppetMasterMode
        | ChoiceResolution::PuppetMasterKeepSelect { .. }
        | ChoiceResolution::RitualOfPainDiscard { .. }
        | ChoiceResolution::ManaOverloadColorSelect
        | ChoiceResolution::ManaOverloadBonusSelect { .. }
        | ChoiceResolution::SourceOpeningDieSelect { .. }
        | ChoiceResolution::MasterOfChaosGoldChoice
        | ChoiceResolution::ManaBoltTokenSelect { .. }
        | ChoiceResolution::SacrificePairSelect { .. }
        | ChoiceResolution::ManaClaimDieSelect { .. }
        | ChoiceResolution::ManaClaimModeSelect { .. }
        | ChoiceResolution::ManaSourceSelect { .. }
        | ChoiceResolution::SongOfWindLake
        | ChoiceResolution::PowerOfCrystalsGainColor { .. }
        | ChoiceResolution::CrystalMasteryGainColor { .. }
        | ChoiceResolution::ManaStormDieSelect { .. }
        | ChoiceResolution::BloodBasicManaSelect { .. }
        | ChoiceResolution::BloodPoweredWoundSelect
        | ChoiceResolution::ManaMeltdownGainCrystal { .. }
        | ChoiceResolution::ManaMeltdownColorSelect { .. }
        | ChoiceResolution::MindReadColorSelect { .. }
        | ChoiceResolution::MindStealSelect { .. }
        | ChoiceResolution::MysteriousBoxUse { .. }
        | ChoiceResolution::OrbOfTwilightColor { .. } => ActionEntityPointers::none(),
    }
}

fn unit_ptr_by_player_idx(
    player: &mk_types::state::PlayerState,
    unit_idx: Option<usize>,
    index_map: &EntityIndexMap,
) -> Option<usize> {
    unit_idx
        .and_then(|idx| player.units.get(idx))
        .and_then(|u| index_map.unit_by_instance_id.get(u.instance_id.as_str()).copied())
}
