use mk_data::cards::CARD_WOUND;
use mk_types::enums::GladeWoundChoice;
use mk_types::legal_action::{
    CardEndTurnDecision, LegalAction, TacticDecisionData, VolkareAttackDecision,
};
use mk_types::pending::{ActivePending, PendingLevelUpReward, PendingTacticDecision, SiteReward};
use mk_types::state::PlayerFlags;

use crate::undo::UndoStack;

use super::cards::{
    contains_combat_forbidden_effect, is_pending_option_dominated_with_categories,
    CombatPlayabilityContext,
};

fn is_mysterious_box_option_blocked(
    state: &mk_types::state::GameState,
    player_idx: usize,
    option: &mk_types::effect::CardEffect,
    in_combat: bool,
) -> bool {
    let inner = match option {
        mk_types::effect::CardEffect::Compound { effects } => effects.first().unwrap_or(option),
        _ => option,
    };
    if in_combat {
        contains_combat_forbidden_effect(inner)
            || !crate::effect_queue::is_resolvable_excluding_hand_index(
                state, player_idx, inner, None,
            )
    } else {
        // Outside combat, keep Option 0/1 legal when the wrapped GainFame(1) is resolvable
        // (pinned by mysterious_box_circlet_powered_resumes_fame_continuation_and_skips_when_empty).
        !crate::effect_queue::is_resolvable_excluding_hand_index(state, player_idx, option, None)
    }
}

pub(super) fn enumerate_pending(
    active: &ActivePending,
    state: &mk_types::state::GameState,
    player_idx: usize,
    undo: &UndoStack,
    actions: &mut Vec<LegalAction>,
) {
    match active {
        ActivePending::Choice(choice) => {
            // Category 7: ResolveChoice by index.
            let player = &state.players[player_idx];
            let is_interacting = player.flags.contains(PlayerFlags::IS_INTERACTING);
            let combat_ctx = crate::pvp::combat_phase_for_state(state)
                .map(|phase| CombatPlayabilityContext::from_state(state, player_idx, phase));
            let pre_filter_len = actions.len();

            let mysterious_box_revealed_id = match &choice.resolution {
                mk_types::pending::ChoiceResolution::MysteriousBoxUse {
                    revealed_artifact_id,
                } => Some(revealed_artifact_id.as_str()),
                _ => None,
            };
            let skip_domination = matches!(
                choice.resolution,
                mk_types::pending::ChoiceResolution::ManaOverloadBonusSelect { .. }
                    | mk_types::pending::ChoiceResolution::MysteriousBoxBannerTarget { .. }
            );
            let allow_inf_explore =
                crate::faction_scenarios::can_use_influence_for_explore(state, player_idx)
                    || crate::commerce::has_active_learning_discount(state, player_idx);
            for (i, option) in choice.options.iter().enumerate() {
                if let Some(revealed_id) = mysterious_box_revealed_id {
                    // Positional contract: 0 = basic (or banner attach), 1 = powered, 2 = skip.
                    if i == 2 {
                        actions.push(LegalAction::ResolveChoice { choice_index: i });
                        continue;
                    }
                    if i == 0 && crate::action_pipeline::is_unit_assigned_banner_artifact(revealed_id) {
                        if !crate::action_pipeline::mysterious_box_banner_eligible_units(
                            state,
                            player_idx,
                            revealed_id,
                        )
                        .is_empty()
                        {
                            actions.push(LegalAction::ResolveChoice { choice_index: i });
                        }
                        continue;
                    }
                    if is_mysterious_box_option_blocked(
                        state,
                        player_idx,
                        option,
                        combat_ctx.is_some(),
                    ) {
                        continue;
                    }
                }
                if !skip_domination {
                    let option_categories: &[mk_data::cards::CardCategory] =
                        match &choice.resolution {
                            mk_types::pending::ChoiceResolution::BoostTarget {
                                eligible_hand_indices,
                            } => {
                                debug_assert_eq!(
                                    eligible_hand_indices.len(),
                                    choice.options.len(),
                                    "BoostTarget eligible_hand_indices must align 1:1 with choice.options"
                                );
                                eligible_hand_indices
                                    .get(i)
                                    .and_then(|&hand_idx| player.hand.get(hand_idx))
                                    .and_then(|card_id| mk_data::cards::get_card(card_id.as_str()))
                                    .map_or(&[], |def| def.powered_categories)
                            }
                            _ => &[],
                        };
                    if is_pending_option_dominated_with_categories(
                        option,
                        option_categories,
                        is_interacting,
                        allow_inf_explore,
                        combat_ctx.as_ref(),
                    ) {
                        continue;
                    }
                }
                actions.push(LegalAction::ResolveChoice { choice_index: i });
            }

            // Safety: if ALL options were filtered, emit them all (don't deadlock).
            if !actions[pre_filter_len..]
                .iter()
                .any(|a| matches!(a, LegalAction::ResolveChoice { .. }))
            {
                for i in 0..choice.options.len() {
                    actions.push(LegalAction::ResolveChoice { choice_index: i });
                }
            }
        }
        ActivePending::DiscardForBonus(dfb) => {
            crate::effect_queue::enumerate_discard_for_bonus_choices(dfb, state, player_idx, actions);
        }
        ActivePending::Decompose(_) => {
            crate::effect_queue::enumerate_decompose_choices(state, player_idx, actions);
        }
        ActivePending::TacticDecision(td) => {
            enumerate_tactic_decision(td, state, player_idx, actions);
        }
        ActivePending::SubsetSelection(ss) => {
            // Auto-regressive subset selection: pick one item or confirm.
            if ss.selected.len() < ss.max_selections {
                for i in 0..ss.pool_size {
                    if ss.selected.contains(&i)
                        || selects_second_leader(state, ss, i)
                        || !mana_search_index_allowed(state, ss, i)
                    {
                        continue;
                    }
                    actions.push(LegalAction::SubsetSelect { index: i });
                }
            }
            // Kind-specific confirm gating
            let can_confirm = match &ss.kind {
                mk_types::pending::SubsetSelectionKind::AttackTargets { .. } => {
                    // Just require at least one target selected.
                    // Sufficiency is checked when ResolveAttack is enumerated.
                    !ss.selected.is_empty()
                }
                mk_types::pending::SubsetSelectionKind::ManaSearch {
                    rerollable_die_indices,
                } => {
                    ss.selected.len() >= ss.min_selections
                        && crate::mana::validate_mana_search_selection(
                            state,
                            rerollable_die_indices,
                            &ss.selected,
                        )
                }
                _ => ss.selected.len() >= ss.min_selections,
            };
            if can_confirm {
                actions.push(LegalAction::SubsetConfirm);
            }
        }
        ActivePending::DeepMineChoice { colors } => {
            for i in 0..colors.len() {
                actions.push(LegalAction::ResolveChoice { choice_index: i });
            }
        }
        ActivePending::SourceOpeningDieChoice { options, .. } => {
            for i in 0..options.len() {
                actions.push(LegalAction::ResolveChoice { choice_index: i });
            }
        }
        ActivePending::VolkareAttack(choice) => {
            let can_full_turn =
                crate::volkare::validate_volkare_full_turn(&state.players[player_idx]).is_ok();
            actions.extend(choice.decisions().filter_map(|decision| {
                if decision == VolkareAttackDecision::FaceVolkareFullTurn && !can_full_turn {
                    None
                } else {
                    Some(LegalAction::ResolveVolkareAttack { decision })
                }
            }));
        }
        ActivePending::GhostlyAttack(choice) => {
            actions.extend(
                choice
                    .decisions()
                    .map(|decision| LegalAction::ResolveGhostlyAttack { decision }),
            );
        }
        ActivePending::PlunderDecision => {
            actions.push(LegalAction::PlunderSite);
            actions.push(LegalAction::DeclinePlunder);
        }
        ActivePending::GladeWoundChoice => {
            let player = &state.players[player_idx];
            let has_hand_wound = player.hand.iter().any(|c| c.as_str() == CARD_WOUND);
            let has_discard_wound = player.discard.iter().any(|c| c.as_str() == CARD_WOUND);
            if has_hand_wound {
                actions.push(LegalAction::ResolveGladeWound {
                    choice: GladeWoundChoice::Hand,
                });
            }
            if has_discard_wound {
                actions.push(LegalAction::ResolveGladeWound {
                    choice: GladeWoundChoice::Discard,
                });
            }
            // If no wounds found (removed by later end-turn steps), offer Skip
            // to clear the pending without deadlocking.
            if !has_hand_wound && !has_discard_wound {
                actions.push(LegalAction::ResolveGladeWound {
                    choice: GladeWoundChoice::Skip,
                });
            }
        }
        ActivePending::UnitAbilityChoice { options, .. } => {
            let combat_phase = crate::pvp::combat_phase_for_state(state);
            let allow_ranged_siege_melee =
                combat_phase == Some(mk_types::enums::CombatPhase::RangedSiege)
                    && crate::combat::has_add_siege_to_attacks(state, player_idx);
            for (i, option) in options.iter().enumerate() {
                if super::units::unit_ability_choice_option_allowed(
                    option,
                    combat_phase,
                    allow_ranged_siege_melee,
                ) {
                    actions.push(LegalAction::ResolveChoice { choice_index: i });
                }
            }
        }
        ActivePending::SelectCombatEnemy { eligible_enemy_ids, .. } => {
            // One ResolveChoice per eligible enemy.
            for i in 0..eligible_enemy_ids.len() {
                actions.push(LegalAction::ResolveChoice { choice_index: i });
            }
        }
        ActivePending::LevelUpReward(reward) => {
            enumerate_level_up_reward(reward, state, player_idx, actions);
        }
        ActivePending::CardEndTurnEffect(ref pending) => {
            match pending.effect {
                mk_types::effect::CardEndTurnEffect::OfferDiscardReclaim { allow_wounds } => {
                    let player = &state.players[player_idx];
                    for (i, card) in player.hand.iter().enumerate() {
                        if allow_wounds || card.as_str() != CARD_WOUND {
                            actions.push(LegalAction::ResolveCardEndTurnEffect {
                                decision: CardEndTurnDecision::SelectDiscard {
                                    discard_index: Some(i),
                                },
                            });
                        }
                    }
                    actions.push(LegalAction::ResolveCardEndTurnEffect {
                        decision: CardEndTurnDecision::Skip,
                    });
                }
                mk_types::effect::CardEndTurnEffect::OfferDeckPlacement {
                    requires_non_empty_deck,
                    ..
                } => {
                    if !requires_non_empty_deck || !state.players[player_idx].deck.is_empty() {
                        actions.push(LegalAction::ResolveCardEndTurnEffect {
                            decision: CardEndTurnDecision::Accept,
                        });
                    }
                    actions.push(LegalAction::ResolveCardEndTurnEffect {
                        decision: CardEndTurnDecision::Skip,
                    });
                }
            }
        }
        ActivePending::BannerProtectionChoice => {
            actions.push(LegalAction::ResolveBannerProtection { remove_all: true });
            actions.push(LegalAction::ResolveBannerProtection { remove_all: false });
        }
        ActivePending::PityWoundChoice => {
            if state.players[player_idx]
                .deck
                .iter()
                .any(|c| c.as_str() == CARD_WOUND)
            {
                actions.push(LegalAction::ResolvePityWound { remove_wound: true });
            }
            actions.push(LegalAction::ResolvePityWound { remove_wound: false });
        }
        ActivePending::SourceOpeningReroll { .. } => {
            actions.push(LegalAction::ResolveSourceOpeningReroll { reroll: true });
            actions.push(LegalAction::ResolveSourceOpeningReroll { reroll: false });
        }
        ActivePending::BookOfWisdom(ref bow) => {
            crate::effect_queue::enumerate_book_of_wisdom_choices(bow, state, player_idx, actions);
        }
        ActivePending::Training(ref t) => {
            crate::effect_queue::enumerate_training_choices(t, state, player_idx, actions);
        }
        ActivePending::MaximalEffect(_) => {
            // Enumerate eligible hand cards (BasicAction or AdvancedAction)
            let player = &state.players[player_idx];
            for idx in crate::effect_queue::eligible_action_hand_indices(&player.hand) {
                actions.push(LegalAction::ResolveMaximalEffect { hand_index: idx });
            }
        }
        ActivePending::Meditation(ref med) => {
            crate::effect_queue::enumerate_meditation_choices(med, state, player_idx, actions);
        }
        ActivePending::SiteRewardChoice { ref reward, reward_index } => {
            enumerate_site_reward_choice(reward, *reward_index, state, player_idx, actions);
        }
        ActivePending::TomeOfAllSpells(ref tome) => {
            crate::effect_queue::enumerate_tome_choices(tome, state, player_idx, actions);
        }
        ActivePending::CircletOfProficiency(ref circlet) => {
            for i in 0..circlet.available_skills.len() {
                actions.push(LegalAction::ResolveCircletOfProficiency {
                    selection_index: i,
                });
            }
        }
        ActivePending::UnitMaintenance(ref entries) => {
            let player = &state.players[player_idx];
            for entry in entries.iter() {
                // Disband option: blocked for Bonds of Loyalty unit while player holds any crystal
                if crate::action_pipeline::can_disband_in_unit_maintenance(
                    player,
                    &entry.unit_instance_id,
                ) {
                    actions.push(LegalAction::ResolveUnitMaintenance {
                        unit_instance_id: entry.unit_instance_id.clone(),
                        keep_unit: false,
                        crystal_color: None,
                        new_mana_token_color: None,
                    });
                }

                // Keep options: one per affordable crystal color × 4 mana token colors
                let crystal_colors = [
                    (mk_types::enums::BasicManaColor::Red, player.crystals.red),
                    (mk_types::enums::BasicManaColor::Blue, player.crystals.blue),
                    (mk_types::enums::BasicManaColor::Green, player.crystals.green),
                    (mk_types::enums::BasicManaColor::White, player.crystals.white),
                ];
                let all_basic = [
                    mk_types::enums::BasicManaColor::Red,
                    mk_types::enums::BasicManaColor::Blue,
                    mk_types::enums::BasicManaColor::Green,
                    mk_types::enums::BasicManaColor::White,
                ];
                for &(color, count) in &crystal_colors {
                    if count == 0 {
                        continue;
                    }
                    for &token_color in &all_basic {
                        actions.push(LegalAction::ResolveUnitMaintenance {
                            unit_instance_id: entry.unit_instance_id.clone(),
                            keep_unit: true,
                            crystal_color: Some(color),
                            new_mana_token_color: Some(token_color),
                        });
                    }
                }
            }
        }
        ActivePending::TerrainCostReduction(ref tcr) => {
            use mk_types::pending::TerrainCostReductionMode;
            match tcr.mode {
                TerrainCostReductionMode::Hex => {
                    for coord in &tcr.available_coordinates {
                        actions.push(LegalAction::ResolveHexCostReduction {
                            coordinate: *coord,
                        });
                    }
                }
                TerrainCostReductionMode::Terrain => {
                    for terrain in &tcr.available_terrains {
                        actions.push(LegalAction::ResolveTerrainCostReduction {
                            terrain: *terrain,
                        });
                    }
                }
            }
        }
        ActivePending::ArtifactSelection(ref selection) => {
            // One SelectArtifact per choice card
            for card_id in &selection.choices {
                actions.push(LegalAction::SelectArtifact {
                    card_id: card_id.clone(),
                });
            }
        }
        ActivePending::CrystalRollColorChoice { .. } => {
            // Player picks a crystal color (filtered by cap)
            let player = &state.players[player_idx];
            let max = crate::mana::MAX_CRYSTALS_PER_COLOR;
            if player.crystals.red < max {
                actions.push(LegalAction::ResolveCrystalRollColor {
                    color: mk_types::enums::BasicManaColor::Red,
                });
            }
            if player.crystals.blue < max {
                actions.push(LegalAction::ResolveCrystalRollColor {
                    color: mk_types::enums::BasicManaColor::Blue,
                });
            }
            if player.crystals.green < max {
                actions.push(LegalAction::ResolveCrystalRollColor {
                    color: mk_types::enums::BasicManaColor::Green,
                });
            }
            if player.crystals.white < max {
                actions.push(LegalAction::ResolveCrystalRollColor {
                    color: mk_types::enums::BasicManaColor::White,
                });
            }
        }
        ActivePending::CrystalChoice { .. } => {
            for color in mk_types::enums::ALL_BASIC_MANA_COLORS {
                actions.push(LegalAction::ResolveCrystalRollColor { color });
            }
        }
        ActivePending::ChallengeRampagingSelection(ref pending) => {
            for &hex in &pending.available_hexes {
                actions.push(LegalAction::AddRampagingHex { hex });
            }
            actions.push(LegalAction::ConfirmRampagingChallenge);
        }
        ActivePending::PursuitMoveChoice(ref pending) => {
            for &target in &pending.candidate_hexes {
                actions.push(LegalAction::ResolvePursuitMove { target });
            }
        }
        ActivePending::SelectSecretSiteHex(ref pending) => {
            for &coord in &pending.candidates {
                actions.push(LegalAction::SelectSecretSiteHex { coord });
            }
        }
        ActivePending::HigherLevelDraft(ref draft) => {
            crate::higher_level_draft::enumerate_higher_level_draft(
                state, player_idx, draft, actions,
            );
        }
        ActivePending::ActionUpgrades(ref pending) => {
            crate::action_upgrades::enumerate_action_upgrades(pending, state, actions);
        }
        ActivePending::InitialAaDraft => {
            if let Some(ref draft) = state.initial_aa_draft {
                if let Some(hand) = draft.hands.get(player_idx) {
                    for selection_index in 0..hand.len() {
                        actions.push(LegalAction::ResolveInitialAaDraft { selection_index });
                    }
                }
            }
        }
        ActivePending::DraftedAaDeckInsert => {
            let len = state.players[player_idx].drafted_aa_cards.len();
            for selection_index in 0..len {
                actions.push(LegalAction::ResolveDraftedAaInsert { selection_index });
            }
        }
        ActivePending::ControlOverOffers {
            can_remove_middle_aa,
            can_remove_middle_spell,
        } => {
            actions.push(LegalAction::ResolveControlOverOffers {
                remove_middle_aa: false,
                remove_middle_spell: false,
            });
            if *can_remove_middle_aa {
                actions.push(LegalAction::ResolveControlOverOffers {
                    remove_middle_aa: true,
                    remove_middle_spell: false,
                });
            }
            if *can_remove_middle_spell {
                actions.push(LegalAction::ResolveControlOverOffers {
                    remove_middle_aa: false,
                    remove_middle_spell: true,
                });
            }
            if *can_remove_middle_aa && *can_remove_middle_spell {
                actions.push(LegalAction::ResolveControlOverOffers {
                    remove_middle_aa: true,
                    remove_middle_spell: true,
                });
            }
        }
        ActivePending::FreeExplore { .. } => {
            for target_center in super::explore::enumerate_free_explore_targets(state) {
                actions.push(LegalAction::Explore { target_center });
            }
            actions.push(LegalAction::SkipFreeExplore);
        }
    }

    // Category 12: Undo.
    if undo.can_undo() {
        actions.push(LegalAction::Undo);
    }
}

fn enumerate_tactic_decision(
    td: &PendingTacticDecision,
    state: &mk_types::state::GameState,
    player_idx: usize,
    actions: &mut Vec<LegalAction>,
) {
    match td {
        PendingTacticDecision::ManaSteal => {
            for (idx, die) in state.source.dice.iter().enumerate() {
                if crate::mana::can_select_mana_steal_die(state, player_idx, die) {
                    actions.push(LegalAction::ResolveTacticDecision {
                        data: TacticDecisionData::ManaSteal { die_index: idx },
                    });
                }
            }
        }
        PendingTacticDecision::Preparation { deck_snapshot } => {
            for idx in 0..deck_snapshot.len() {
                actions.push(LegalAction::ResolveTacticDecision {
                    data: TacticDecisionData::Preparation { deck_card_index: idx },
                });
            }
        }
        PendingTacticDecision::SparingPower => {
            // Stash: only if deck not empty
            if !state.players[player_idx].deck.is_empty() {
                actions.push(LegalAction::ResolveTacticDecision {
                    data: TacticDecisionData::SparingPowerStash,
                });
            }
            // Take: always available
            actions.push(LegalAction::ResolveTacticDecision {
                data: TacticDecisionData::SparingPowerTake,
            });
        }
        PendingTacticDecision::LongNight { .. } => {
            actions.push(LegalAction::ResolveTacticDecision {
                data: TacticDecisionData::LongNightActivate,
            });
            actions.push(LegalAction::ResolveTacticDecision {
                data: TacticDecisionData::LongNightSkip,
            });
        }
    }
}

fn enumerate_level_up_reward(
    reward: &PendingLevelUpReward,
    state: &mk_types::state::GameState,
    player_idx: usize,
    actions: &mut Vec<LegalAction>,
) {
    use mk_types::pending::LevelUpRewardPhase;
    match reward.phase {
        LevelUpRewardPhase::SelectSkill => {
            // Option A: Choose from drawn hero skills (then pick any AA next).
            for (i, _skill) in reward.drawn_skills.iter().enumerate() {
                actions.push(LegalAction::ChooseLevelUpSkill {
                    skill_index: i,
                    from_common_pool: false,
                });
            }
            // Option B: Choose from common skill pool (forced lowest AA, auto-resolved).
            // Rulebook: players may only take another hero's skill token on level-up.
            let hero = state.players[player_idx].hero;
            for (i, skill) in state.offers.common_skills.iter().enumerate() {
                if crate::action_pipeline::is_common_pool_skill_selectable_for_level_up(hero, skill)
                {
                    actions.push(LegalAction::ChooseLevelUpSkill {
                        skill_index: i,
                        from_common_pool: true,
                    });
                }
            }
        }
        LevelUpRewardPhase::SelectAdvancedAction => {
            // Step 2: pick any AA from the offer.
            for aa in &state.offers.advanced_actions {
                actions.push(LegalAction::ChooseLevelUpAdvancedAction {
                    advanced_action_id: aa.clone(),
                });
            }
        }
    }
}

fn enumerate_site_reward_choice(
    reward: &SiteReward,
    reward_index: usize,
    state: &mk_types::state::GameState,
    player_idx: usize,
    actions: &mut Vec<LegalAction>,
) {
    match reward {
        SiteReward::Spell { .. } => {
            for (idx, card_id) in state.offers.spells.iter().enumerate() {
                actions.push(LegalAction::SelectReward {
                    card_id: card_id.clone(),
                    reward_index: idx,
                    unit_id: None,
                });
            }
        }
        SiteReward::AdvancedAction { .. } => {
            for (idx, card_id) in state.offers.advanced_actions.iter().enumerate() {
                actions.push(LegalAction::SelectReward {
                    card_id: card_id.clone(),
                    reward_index: idx,
                    unit_id: None,
                });
            }
        }
        SiteReward::Unit => {
            let player = &state.players[player_idx];
            let available_slots =
                crate::commerce::player_command_slots(player).saturating_sub(player.units.len());

            if available_slots > 0 {
                // Has room: offer each unit from the offer
                for (idx, unit_id) in state.offers.units.iter().enumerate() {
                    actions.push(LegalAction::SelectReward {
                        card_id: mk_types::ids::CardId::from(unit_id.as_str()),
                        reward_index: idx,
                        unit_id: Some(unit_id.clone()),
                    });
                }
            } else {
                // No room: must disband an existing (non-Bonds) unit to take reward, or forfeit
                for existing_unit in &player.units {
                    if player.bonds_of_loyalty_unit_instance_id.as_ref()
                        == Some(&existing_unit.instance_id)
                    {
                        continue;
                    }
                    for offer_unit_id in &state.offers.units {
                        actions.push(LegalAction::DisbandUnitForReward {
                            unit_instance_id: existing_unit.instance_id.clone(),
                            reward_unit_id: offer_unit_id.clone(),
                        });
                    }
                }
            }

            // Always can forfeit
            actions.push(LegalAction::ForfeitUnitReward);
        }
        _ => {
            // CrystalRoll, CrystalChoice, AllBasicCrystals, Artifact, Fame, DungeonRoll,
            // and Compound are resolved or promoted without SiteRewardChoice.
            panic!(
                "enumerate_site_reward_choice: unexpected reward type at index {}: {:?}",
                reward_index, reward
            );
        }
    }
}


/// An attack may target only one Faction Leader, so once one is picked the rest of
/// the pool's leaders are not offered.
fn selects_second_leader(
    state: &mk_types::state::GameState,
    ss: &mk_types::pending::SubsetSelectionState,
    index: usize,
) -> bool {
    let mk_types::pending::SubsetSelectionKind::AttackTargets { eligible_instance_ids, .. } =
        &ss.kind
    else {
        return false;
    };
    state.combat.as_deref().is_some_and(|combat| {
        crate::combat_resolution::is_second_leader_selection(
            combat,
            eligible_instance_ids.as_slice(),
            &ss.selected,
            index,
        )
    })
}

/// Mana Search must pick gold (depleted) dice before any non-gold Source dice.
fn mana_search_index_allowed(
    state: &mk_types::state::GameState,
    ss: &mk_types::pending::SubsetSelectionState,
    index: usize,
) -> bool {
    let mk_types::pending::SubsetSelectionKind::ManaSearch {
        rerollable_die_indices,
    } = &ss.kind
    else {
        return true;
    };
    crate::mana::is_mana_search_pool_index_selectable(
        state,
        rerollable_die_indices,
        &ss.selected,
        index,
    )
}
