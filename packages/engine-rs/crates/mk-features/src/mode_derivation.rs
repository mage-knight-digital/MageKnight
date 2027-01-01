//! Mode derivation — maps game state to one of 27 mode strings.
//!
//! The mode tells the network what "phase" the game is in, which determines
//! what kinds of actions are available.

use mk_types::enums::{GamePhase, RoundPhase};
use mk_types::pending::ActivePending;
use mk_types::state::GameState;

use crate::vocab::{
    MODE_HERO_AUCTION, MODE_INTERACTIVE_COMBAT_SELECTION, MODE_PENDING_ACTION_UPGRADES,
    MODE_PENDING_CONTROL_OVER_OFFERS, MODE_PENDING_DRAFTED_AA_INSERT, MODE_PENDING_FREE_EXPLORE,
    MODE_PENDING_GHOSTLY_ATTACK, MODE_PENDING_HIGHER_LEVEL_DRAFT, MODE_PENDING_INITIAL_AA_DRAFT,
    MODE_PENDING_PITY_WOUND,
    MODE_PENDING_PURSUIT_MOVE_CHOICE, MODE_PENDING_RAMPAGING_CHALLENGE,
    MODE_PENDING_SELECT_SECRET_SITE_HEX, MODE_PENDING_VOLKARE_ATTACK, MODE_PENDING_VOLKARE_COOP,
    MODE_PVP_DEFENDER_ATTENDANCE, MODE_VOCAB,
};

/// Derive the mode string from game state and return its MODE_VOCAB index.
pub fn derive_mode(state: &GameState, player_idx: usize) -> u16 {
    let mode_str = derive_mode_str(state, player_idx);
    MODE_VOCAB.encode(mode_str)
}

/// Derive the mode string from game state.
pub fn derive_mode_str(state: &GameState, player_idx: usize) -> &'static str {
    if state.phase == GamePhase::Setup {
        return MODE_HERO_AUCTION;
    }
    let player = &state.players[player_idx];

    // Pre-game Higher-Level Start / setup rewards and pre-draw Pity choice occur
    // before tactics selection completes.
    match player.pending.active {
        Some(ActivePending::LevelUpReward(_)) => return "pending_level_up",
        Some(ActivePending::HigherLevelDraft(_)) => return MODE_PENDING_HIGHER_LEVEL_DRAFT,
        Some(ActivePending::ActionUpgrades(_)) => return MODE_PENDING_ACTION_UPGRADES,
        Some(ActivePending::InitialAaDraft) => return MODE_PENDING_INITIAL_AA_DRAFT,
        Some(ActivePending::DraftedAaDeckInsert) => return MODE_PENDING_DRAFTED_AA_INSERT,
        Some(ActivePending::PityWoundChoice) => return MODE_PENDING_PITY_WOUND,
        _ => {}
    }

    // Tactics selection and cooperative tactic removal (RL trains solo only, so reuse
    // the existing tactics_selection mode to avoid shifting FEATURE_VOCABULARY_VERSION).
    if matches!(
        state.round_phase,
        RoundPhase::TacticsSelection | RoundPhase::TacticRemoval
    ) {
        return "tactics_selection";
    }

    // Check for active pending state
    if let Some(ref pending) = player.pending.active {
        return match pending {
            ActivePending::Choice(_) => "pending_choice",
            ActivePending::DiscardForBonus(_) => "pending_discard_for_bonus",
            ActivePending::Decompose(_) => "pending_decompose",
            ActivePending::MaximalEffect(_) => "pending_maximal_effect",
            ActivePending::BookOfWisdom(_) => "pending_book_of_wisdom",
            ActivePending::Training(_) => "pending_training",
            ActivePending::TacticDecision(_) => "pending_tactic_decision",
            ActivePending::LevelUpReward(_) => "pending_level_up",
            ActivePending::DeepMineChoice { .. } => "pending_deep_mine",
            ActivePending::GladeWoundChoice => "pending_glade_wound",
            ActivePending::PityWoundChoice => MODE_PENDING_PITY_WOUND,
            ActivePending::BannerProtectionChoice => "pending_banner_protection",
            // WHY: Reuse existing reroll mode token to avoid shifting FEATURE_VOCABULARY_VERSION;
            // action_type (`RESOLVE_CHOICE` + color one-hot vs `RESOLVE_SOURCE_OPENING_REROLL`)
            // distinguishes the two steps for the policy.
            ActivePending::SourceOpeningDieChoice { .. }
            | ActivePending::SourceOpeningReroll { .. } => "pending_source_opening_reroll",
            ActivePending::Meditation(_) => "pending_meditation",
            ActivePending::VolkareAttack(_) => MODE_PENDING_VOLKARE_ATTACK,
            ActivePending::GhostlyAttack(_) => MODE_PENDING_GHOSTLY_ATTACK,
            ActivePending::PlunderDecision => "pending_plunder_decision",
            ActivePending::FreeExplore { .. } => MODE_PENDING_FREE_EXPLORE,
            ActivePending::UnitMaintenance(_) => "pending_unit_maintenance",
            ActivePending::TerrainCostReduction(ref tcr) => {
                match tcr.mode {
                    mk_types::pending::TerrainCostReductionMode::Hex => "pending_hex_cost_reduction",
                    mk_types::pending::TerrainCostReductionMode::Terrain => "pending_terrain_cost_reduction",
                }
            }
            ActivePending::CardEndTurnEffect(pending) => match pending.effect {
                mk_types::effect::CardEndTurnEffect::OfferDiscardReclaim { .. } => {
                    "pending_crystal_joy_reclaim"
                }
                // Preserve the existing RL pending-mode token for deck-placement effects.
                mk_types::effect::CardEndTurnEffect::OfferDeckPlacement { .. } => "pending_steady_tempo",
            },
            ActivePending::UnitAbilityChoice { .. } => "pending_choice",
            ActivePending::SubsetSelection(_) => "pending_choice",
            ActivePending::SelectCombatEnemy { .. } => "pending_choice",
            ActivePending::SiteRewardChoice { .. } => "pending_reward",
            ActivePending::TomeOfAllSpells(_) => "pending_choice",
            ActivePending::CircletOfProficiency(_) => "pending_choice",
            ActivePending::ArtifactSelection(_) => "pending_artifact_selection",
            ActivePending::CrystalRollColorChoice { .. }
            | ActivePending::CrystalChoice { .. } => "pending_crystal_roll",
            ActivePending::ChallengeRampagingSelection(_) => MODE_PENDING_RAMPAGING_CHALLENGE,
            ActivePending::PursuitMoveChoice(_) => MODE_PENDING_PURSUIT_MOVE_CHOICE,
            ActivePending::ControlOverOffers { .. } => MODE_PENDING_CONTROL_OVER_OFFERS,
            ActivePending::SelectSecretSiteHex(_) => MODE_PENDING_SELECT_SECRET_SITE_HEX,
            ActivePending::HigherLevelDraft(_) => MODE_PENDING_HIGHER_LEVEL_DRAFT,
            ActivePending::ActionUpgrades(_) => MODE_PENDING_ACTION_UPGRADES,
            ActivePending::InitialAaDraft => MODE_PENDING_INITIAL_AA_DRAFT,
            ActivePending::DraftedAaDeckInsert => MODE_PENDING_DRAFTED_AA_INSERT,
        };
    }

    // Check deferred pending for rewards/level-ups/free explores
    for deferred in &player.pending.deferred {
        match deferred {
            mk_types::pending::DeferredPending::Rewards(_)
                if player.end_turn_step == mk_types::state::EndTurnStage::CombatRewards =>
            {
                return "pending_reward";
            }
            mk_types::pending::DeferredPending::LevelUpRewards(_) => return "pending_level_up",
            mk_types::pending::DeferredPending::FreeExplores(_) => {
                return MODE_PENDING_FREE_EXPLORE
            }
            _ => {}
        }
    }

    // Volkare cooperative combat proposal / response gate.
    if state.pending_volkare_coop.as_ref().is_some_and(|c| {
        matches!(
            c.phase,
            mk_types::state::VolkareCoopPhase::Proposing
                | mk_types::state::VolkareCoopPhase::AwaitingResponses
        )
    }) {
        return MODE_PENDING_VOLKARE_COOP;
    }

    // PvP defender attendance window
    if state
        .pvp_combat
        .as_ref()
        .is_some_and(|p| p.phase == mk_types::enums::PvpCombatPhase::DefenderAttendance)
    {
        return MODE_PVP_DEFENDER_ATTENDANCE;
    }

    // Interactive Combat overseer color selection gate
    if state
        .combat
        .as_deref()
        .and_then(|c| c.interactive_combat.as_ref())
        .is_some_and(|ic| {
            ic.reveal_status == mk_types::state::InteractiveCombatRevealStatus::AwaitingSelection
        })
    {
        return MODE_INTERACTIVE_COMBAT_SELECTION;
    }

    // Combat mode (PvE or PvP Ranged/Siege/Melee)
    if mk_engine::pvp::is_in_any_combat(state) {
        return "combat";
    }

    "normal_turn"
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use mk_engine::setup::{create_solo_game, place_initial_tiles};
    use mk_types::effect::{CardDeckPosition, CardEndTurnEffect};
    use mk_types::enums::{DiscardForBonusFilter, Hero, RoundPhase};
    use mk_types::ids::{CardId, PlayerId, SourceDieId, UnitInstanceId};
    use mk_types::pending::{
        ActivePending, BookOfWisdomPhase, ChoiceResolution, DeferredPending, EffectMode,
        LevelUpRewardPhase, MeditationPhase, PendingArtifactSelection, PendingBookOfWisdom,
        PendingCardEndTurnEffect, PendingChoice, PendingDecompose, PendingDiscardForBonus,
        PendingLevelUpReward, PendingMaximalEffect, PendingMeditation, PendingTacticDecision,
        PendingTerrainCostReduction, PendingTraining, PendingVolkareAttackChoice,
        SelectEnemyTemplate, SiteReward, SubsetSelectionKind, SubsetSelectionState,
        TerrainCostReductionMode,
    };
    use mk_types::state::CombatState;

    use super::*;
    use mk_data::cards::CARD_MARCH;

    const TEST_DIE_ID: &str = "die_0";
    const TEST_PLAYER_ID: &str = "player_0";
    const TEST_UNIT_INST_ID: &str = "unit_0";

    fn base_turn_state() -> GameState {
        let mut state = create_solo_game(1, Hero::Arythea);
        place_initial_tiles(&mut state);
        state.round_phase = RoundPhase::PlayerTurns;
        state
    }

    #[test]
    fn normal_turn_mode() {
        let state = base_turn_state();
        assert_eq!(derive_mode_str(&state, 0), "normal_turn");
        assert!(derive_mode(&state, 0) > 0);
    }

    #[test]
    fn combat_mode() {
        let mut state = base_turn_state();
        state.combat = Some(Box::new(CombatState::default()));
        assert_eq!(derive_mode_str(&state, 0), "combat");
        assert!(derive_mode(&state, 0) > 0);
    }

    #[test]
    fn derived_modes_match_mode_vocab_exactly() {
        let card = CardId::from(CARD_MARCH);
        let active_pendings: Vec<(ActivePending, &str)> = vec![
            (
                ActivePending::Choice(PendingChoice {
                    card_id: Some(card.clone()),
                    skill_id: None,
                    unit_instance_id: None,
                    options: vec![],
                    continuation: vec![],
                    movement_bonus_applied: false,
                    resolution: ChoiceResolution::Standard,
                }),
                "pending_choice",
            ),
            (
                ActivePending::DiscardForBonus(PendingDiscardForBonus {
                    source_card_id: card.clone(),
                    choice_options: vec![],
                    bonus_per_card: 1,
                    max_discards: 1,
                    discard_filter: DiscardForBonusFilter::AnyMaxOneWound,
                }),
                "pending_discard_for_bonus",
            ),
            (
                ActivePending::Decompose(PendingDecompose {
                    source_card_id: card.clone(),
                    mode: EffectMode::Basic,
                }),
                "pending_decompose",
            ),
            (
                ActivePending::MaximalEffect(PendingMaximalEffect {
                    source_card_id: card.clone(),
                    multiplier: 2,
                    effect_kind: EffectMode::Basic,
                }),
                "pending_maximal_effect",
            ),
            (
                ActivePending::BookOfWisdom(PendingBookOfWisdom {
                    source_card_id: card.clone(),
                    mode: EffectMode::Basic,
                    phase: BookOfWisdomPhase::SelectCard,
                    thrown_card_color: None,
                    available_offer_cards: Default::default(),
                }),
                "pending_book_of_wisdom",
            ),
            (
                ActivePending::Training(PendingTraining {
                    source_card_id: card.clone(),
                    mode: EffectMode::Basic,
                    phase: BookOfWisdomPhase::SelectCard,
                    thrown_card_color: None,
                    available_offer_cards: Default::default(),
                }),
                "pending_training",
            ),
            (
                ActivePending::TacticDecision(PendingTacticDecision::ManaSteal),
                "pending_tactic_decision",
            ),
            (
                ActivePending::LevelUpReward(PendingLevelUpReward {
                    level: 2,
                    drawn_skills: Default::default(),
                    phase: LevelUpRewardPhase::SelectSkill,
                }),
                "pending_level_up",
            ),
            (
                ActivePending::DeepMineChoice {
                    colors: Default::default(),
                },
                "pending_deep_mine",
            ),
            (ActivePending::GladeWoundChoice, "pending_glade_wound"),
            (ActivePending::PityWoundChoice, MODE_PENDING_PITY_WOUND),
            (
                ActivePending::BannerProtectionChoice,
                "pending_banner_protection",
            ),
            (
                ActivePending::SourceOpeningDieChoice {
                    owner_id: PlayerId::from(TEST_PLAYER_ID),
                    options: Default::default(),
                },
                "pending_source_opening_reroll",
            ),
            (
                ActivePending::SourceOpeningReroll {
                    die_id: SourceDieId::from(TEST_DIE_ID),
                },
                "pending_source_opening_reroll",
            ),
            (
                ActivePending::Meditation(PendingMeditation {
                    version: EffectMode::Basic,
                    phase: MeditationPhase::SelectCards,
                    selected_card_ids: vec![],
                    selected_discard_indices: vec![],
                }),
                "pending_meditation",
            ),
            (
                ActivePending::VolkareAttack(PendingVolkareAttackChoice {
                    can_flee: false,
                    token_already_flipped: true,
                }),
                MODE_PENDING_VOLKARE_ATTACK,
            ),
            (
                ActivePending::GhostlyAttack(mk_types::pending::PendingGhostlyAttackChoice {
                    token_ids: vec![],
                    token_already_flipped: false,
                }),
                MODE_PENDING_GHOSTLY_ATTACK,
            ),
            (ActivePending::PlunderDecision, "pending_plunder_decision"),
            (
                ActivePending::UnitMaintenance(Default::default()),
                "pending_unit_maintenance",
            ),
            (
                ActivePending::TerrainCostReduction(PendingTerrainCostReduction {
                    mode: TerrainCostReductionMode::Hex,
                    reduction: 1,
                    minimum_cost: 0,
                    source_card_id: None,
                    available_coordinates: vec![],
                    available_terrains: vec![],
                }),
                "pending_hex_cost_reduction",
            ),
            (
                ActivePending::TerrainCostReduction(PendingTerrainCostReduction {
                    mode: TerrainCostReductionMode::Terrain,
                    reduction: 1,
                    minimum_cost: 0,
                    source_card_id: None,
                    available_coordinates: vec![],
                    available_terrains: vec![],
                }),
                "pending_terrain_cost_reduction",
            ),
            (
                ActivePending::CardEndTurnEffect(PendingCardEndTurnEffect {
                    source_card_id: card.clone(),
                    effect: CardEndTurnEffect::OfferDiscardReclaim {
                        allow_wounds: false,
                    },
                }),
                "pending_crystal_joy_reclaim",
            ),
            (
                ActivePending::CardEndTurnEffect(PendingCardEndTurnEffect {
                    source_card_id: card.clone(),
                    effect: CardEndTurnEffect::OfferDeckPlacement {
                        destination: CardDeckPosition::Top,
                        requires_non_empty_deck: false,
                    },
                }),
                "pending_steady_tempo",
            ),
            (
                ActivePending::UnitAbilityChoice {
                    unit_instance_id: UnitInstanceId::from(TEST_UNIT_INST_ID),
                    options: vec![],
                    wound_self: false,
                    remaining_choices: 0,
                },
                "pending_choice",
            ),
            (
                ActivePending::SubsetSelection(SubsetSelectionState {
                    kind: SubsetSelectionKind::Rethink,
                    pool_size: 1,
                    max_selections: 1,
                    min_selections: 0,
                    selected: vec![],
                }),
                "pending_choice",
            ),
            (
                ActivePending::SelectCombatEnemy {
                    unit_instance_id: None,
                    card_id: None,
                    unit_mana_cost: None,
                    eligible_enemy_ids: vec![],
                    template: SelectEnemyTemplate::new(),
                    continuation: vec![],
                },
                "pending_choice",
            ),
            (
                ActivePending::SiteRewardChoice {
                    reward: SiteReward::Spell { count: 1 },
                    reward_index: 0,
                },
                "pending_reward",
            ),
            (
                ActivePending::ArtifactSelection(PendingArtifactSelection {
                    choices: Default::default(),
                    keep_count: 1,
                }),
                "pending_artifact_selection",
            ),
            (
                ActivePending::CrystalRollColorChoice {
                    remaining_rolls: 1,
                },
                "pending_crystal_roll",
            ),
            (
                ActivePending::ChallengeRampagingSelection(
                    mk_types::pending::PendingRampagingChallenge {
                        selected_hexes: vec![],
                        available_hexes: vec![],
                        origin: mk_types::pending::RampagingChallengeOrigin::Voluntary,
                    },
                ),
                MODE_PENDING_RAMPAGING_CHALLENGE,
            ),
            (
                ActivePending::PursuitMoveChoice(
                    mk_types::pending::PendingPursuitMoveChoice {
                        pursuer_id: 1,
                        enemy_id: mk_types::ids::EnemyId::from("prowlers"),
                        from: mk_types::hex::HexCoord::new(1, 1),
                        candidate_hexes: vec![mk_types::hex::HexCoord::new(0, 1)],
                        remaining_pursuer_ids: vec![],
                        resume_end_turn: false,
                        deferred_action: None,
                    },
                ),
                MODE_PENDING_PURSUIT_MOVE_CHOICE,
            ),
            (
                ActivePending::ControlOverOffers {
                    can_remove_middle_aa: true,
                    can_remove_middle_spell: true,
                },
                MODE_PENDING_CONTROL_OVER_OFFERS,
            ),
            (
                ActivePending::SelectSecretSiteHex(mk_types::pending::PendingSecretSiteChoice {
                    source_coord: mk_types::hex::HexCoord::new(0, 0),
                    source_site: mk_types::enums::SiteType::Village,
                    placed_site_type: mk_types::enums::SiteType::Dungeon,
                    candidates: vec![mk_types::hex::HexCoord::new(1, 0)],
                    queued_triggers: vec![],
                    setup_round_robin: false,
                }),
                MODE_PENDING_SELECT_SECRET_SITE_HEX,
            ),
            (
                ActivePending::HigherLevelDraft(mk_types::pending::PendingHigherLevelDraft {
                    starting_level: 3,
                    influence_remaining: 18,
                    free_aas_remaining: 1,
                    drawn_aas: vec![],
                    drawn_units: vec![],
                    drawn_spells: vec![],
                    drawn_artifacts: vec![],
                    purchased_cards: vec![],
                }),
                MODE_PENDING_HIGHER_LEVEL_DRAFT,
            ),
            (
                ActivePending::ActionUpgrades(mk_types::pending::PendingActionUpgrades {
                    phase: mk_types::pending::ActionUpgradesPhase::SelectNewAa,
                    throwable_cards: vec![],
                    selected_aa_index: None,
                }),
                MODE_PENDING_ACTION_UPGRADES,
            ),
            (
                ActivePending::FreeExplore { remaining: 1 },
                MODE_PENDING_FREE_EXPLORE,
            ),
            (ActivePending::InitialAaDraft, MODE_PENDING_INITIAL_AA_DRAFT),
            (
                ActivePending::DraftedAaDeckInsert,
                MODE_PENDING_DRAFTED_AA_INSERT,
            ),
        ];

        let mut cases: Vec<(GameState, &str)> = Vec::new();
        // TacticsSelection phase
        let mut tactics = base_turn_state();
        tactics.round_phase = RoundPhase::TacticsSelection;
        cases.push((tactics, "tactics_selection"));
        // Normal turn and combat
        cases.push((base_turn_state(), "normal_turn"));
        // Combat mode
        let mut combat = base_turn_state();
        combat.combat = Some(Box::new(CombatState::default()));
        cases.push((combat, "combat"));
        // PvP Defender Attendance mode
        let mut pvp_att = base_turn_state();
        pvp_att.pvp_combat = Some(Box::new(mk_types::state::PvpCombatState {
            aggressor_id: mk_types::ids::PlayerId::from("player_0"),
            aggressor_idx: 0,
            defender_id: mk_types::ids::PlayerId::from("player_1"),
            defender_idx: 1,
            combat_hex_coord: mk_types::hex::HexCoord::new(0, 0),
            aggressor_origin: None,
            is_at_fortified_site: false,
            phase: mk_types::enums::PvpCombatPhase::DefenderAttendance,
            sub_phase: mk_types::enums::PvpSubPhase::Attack,
            current_attacker_id: None,
            defender_attendance: None,
            consecutive_passes: 0,
            pre_attendance_plunder_checked: false,
            pending_attack: None,
            swiftness_removed: false,
            current_attack_unit_ids: Vec::new(),
            current_attack_unit_pools: Default::default(),
            current_block_unit_ids: Vec::new(),
            current_attack_mana_spent: 0,
            last_block_reduced_to_zero_by: None,
            blocked_units_by_player: Default::default(),
            blocked_enemy_counts_by_player: Default::default(),
            possessed_attacks: Default::default(),
            deferred_melee_attacks: Default::default(),
            wounds_to_hand_by_player: Default::default(),
            non_enemy_wounds_to_hand_pre_attack: Default::default(),
        }));
        cases.push((pvp_att, MODE_PVP_DEFENDER_ATTENDANCE));
        // Every active pending branch
        for (pending, expected) in active_pendings {
            let mut s = base_turn_state();
            s.players[0].pending.active = Some(pending);
            cases.push((s, expected));
        }
        // Deferred rewards report pending_reward only during EndTurnStage::CombatRewards
        let mut deferred_reward = base_turn_state();
        deferred_reward.players[0].end_turn_step = mk_types::state::EndTurnStage::CombatRewards;
        deferred_reward
            .players[0]
            .pending
            .deferred
            .push(DeferredPending::Rewards(Default::default()));
        cases.push((deferred_reward, "pending_reward"));
        let mut mid_turn_deferred_reward = base_turn_state();
        mid_turn_deferred_reward
            .players[0]
            .pending
            .deferred
            .push(DeferredPending::Rewards(Default::default()));
        cases.push((mid_turn_deferred_reward, "normal_turn"));
        let mut deferred_lvl = base_turn_state();
        deferred_lvl
            .players[0]
            .pending
            .deferred
            .push(DeferredPending::LevelUpRewards(vec![PendingLevelUpReward {
                level: 2,
                drawn_skills: Default::default(),
                phase: LevelUpRewardPhase::SelectSkill,
            }]));
        cases.push((deferred_lvl, "pending_level_up"));
        let mut volkare_coop = base_turn_state();
        volkare_coop.pending_volkare_coop = Some(mk_types::state::PendingVolkareCoopState {
            mode: mk_types::state::VolkareCoopMode::Defense,
            phase: mk_types::state::VolkareCoopPhase::Proposing,
            volkare_coord: mk_types::hex::HexCoord::new(0, 0),
            proposer_idx: 0,
            eligible_defender_idxs: vec![0, 1],
            invited_player_idxs: Vec::new(),
            distribution: Vec::new(),
            accepted_player_idxs: Vec::new(),
            shared_die_color: None,
            participants: Vec::new(),
            active_participant_idx: 0,
            claimed_provoked_hexes: Vec::new(),
        });
        cases.push((volkare_coop, MODE_PENDING_VOLKARE_COOP));
        let mut hero_auction = base_turn_state();
        hero_auction.phase = GamePhase::Setup;
        cases.push((hero_auction, MODE_HERO_AUCTION));
        let mut ic_awaiting = base_turn_state();
        ic_awaiting.combat = Some(Box::new(mk_types::state::CombatState {
            interactive_combat: Some(mk_types::state::InteractiveCombatState {
                overseer_id: mk_types::ids::PlayerId::from("p1"),
                target_enemy_instance_id: mk_types::ids::CombatInstanceId::from("enemy_0"),
                selected_color: None,
                reveal_status: mk_types::state::InteractiveCombatRevealStatus::AwaitingSelection,
                bonus_fame_settled: false,
            }),
            ..Default::default()
        }));
        cases.push((ic_awaiting, MODE_INTERACTIVE_COMBAT_SELECTION));

        let mut derived = BTreeSet::new();
        for (s, expected) in &cases {
            let mode_str = derive_mode_str(s, 0);
            assert_eq!(mode_str, *expected);
            let mode_id = derive_mode(s, 0);
            assert!(mode_id > 0, "derived mode '{mode_str}' mapped to <UNK>");
            assert_eq!(MODE_VOCAB.decode(mode_id), Some(mode_str));
            derived.insert(mode_str);
        }

        let vocab_entries: BTreeSet<&str> = MODE_VOCAB.values().iter().copied().collect();
        assert_eq!(derived, vocab_entries);
    }

    #[test]
    fn level_up_reward_during_tactics_selection_derives_pending_level_up() {
        let mut state = base_turn_state();
        state.round_phase = RoundPhase::TacticsSelection;
        state.players[0].pending.active = Some(ActivePending::LevelUpReward(PendingLevelUpReward {
            level: 2,
            drawn_skills: Default::default(),
            phase: LevelUpRewardPhase::SelectSkill,
        }));
        assert_eq!(derive_mode_str(&state, 0), "pending_level_up");
    }
}
