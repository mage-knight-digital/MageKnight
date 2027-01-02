//! State filtering — convert `GameState` to `ClientGameState`.
//!
//! Hides private information (other players' hands, deck contents, unrevealed
//! enemies/tiles) and hydrates combat enemy definitions from `mk-data`.

use mk_data::faction_leaders::{get_faction_leader_level_stats, leader_id_for_faction};
use mk_types::client_state::*;
use mk_types::enums::*;
use mk_types::ids::{CardId, PlayerId, SkillId, TacticId, UnitInstanceId};
use mk_types::pending::{
    ActivePending, ChoiceResolution, PendingChoice, PvpBlockEffectTargetKind, SubsetSelectionKind,
    TerrainCostReductionMode, TomeOfAllSpellsPhase,
};
use mk_types::state::*;
use std::collections::BTreeMap;

pub const PENDING_PHASE_SELECT_CARD: &str = "select_card";
pub const PENDING_PHASE_SELECT_SPELL: &str = "select_spell";
pub const PENDING_PHASE_HEX_COST_REDUCTION: &str = "hex";
pub const PENDING_PHASE_TERRAIN_COST_REDUCTION: &str = "terrain";

const PENDING_KIND_VOLKARE_ATTACK: &str = "volkare_attack";
const PENDING_KIND_GHOSTLY_ATTACK: &str = "ghostly_attack";
const PENDING_KIND_CRYSTAL_CHOICE: &str = "crystal_choice";
const PENDING_KIND_CHALLENGE_RAMPAGING_SELECTION: &str = "challenge_rampaging_selection";
pub const PENDING_KIND_CONTROL_OVER_OFFERS: &str = "control_over_offers";
pub const PENDING_KIND_SELECT_SECRET_SITE_HEX: &str = "select_secret_site_hex";
pub const PENDING_KIND_HIGHER_LEVEL_DRAFT: &str = "higher_level_draft";
pub const PENDING_KIND_ACTION_UPGRADES: &str = "action_upgrades";
pub const PENDING_KIND_FREE_EXPLORE: &str = "free_explore";
pub const PENDING_KIND_INITIAL_AA_DRAFT: &str = "initial_aa_draft";
pub const PENDING_KIND_DRAFTED_AA_DECK_INSERT: &str = "drafted_aa_deck_insert";
pub const PENDING_KIND_SOURCE_OPENING_DIE_CHOICE: &str = "source_opening_die_choice";
const SUBSET_KIND_RETHINK: &str = "rethink";
const SUBSET_KIND_MIDNIGHT_MEDITATION: &str = "midnight_meditation";
const SUBSET_KIND_MANA_SEARCH: &str = "mana_search";
const SUBSET_KIND_ATTACK_TARGETS: &str = "attack_targets";
const SUBSET_KIND_REST_WOUND_DISCARD: &str = "rest_wound_discard";
const SUBSET_KIND_DISCARD_CARDS_FOR_ATTACK: &str = "discard_cards_for_attack";

/// Canonical snake_case label for a `SubsetSelectionKind` shared by client state
/// projection (`pending.kind`) and pipeline event synthesis.
pub(crate) fn subset_selection_kind_label(kind: &SubsetSelectionKind) -> &'static str {
    match kind {
        SubsetSelectionKind::Rethink => SUBSET_KIND_RETHINK,
        SubsetSelectionKind::MidnightMeditation => SUBSET_KIND_MIDNIGHT_MEDITATION,
        SubsetSelectionKind::ManaSearch { .. } => SUBSET_KIND_MANA_SEARCH,
        SubsetSelectionKind::AttackTargets { .. } => SUBSET_KIND_ATTACK_TARGETS,
        SubsetSelectionKind::RestWoundDiscard { .. } => SUBSET_KIND_REST_WOUND_DISCARD,
        SubsetSelectionKind::DiscardCardsForAttack { .. } => SUBSET_KIND_DISCARD_CARDS_FOR_ATTACK,
    }
}

/// Convert full game state to a client-visible view for a specific player.
///
/// The `for_player_id` determines which player sees full hand cards vs counts.
pub fn to_client_state(state: &GameState, for_player_id: &PlayerId) -> ClientGameState {
    let current_player_id = resolve_current_player_id(state);
    let concede_allowed = state
        .players
        .iter()
        .position(|p| p.id == *for_player_id)
        .is_some_and(|idx| crate::end_turn::can_concede(state, idx).is_ok());

    ClientGameState {
        phase: state.phase,
        round_phase: state.round_phase,
        time_of_day: state.time_of_day,
        round: state.round,
        current_player_id: current_player_id.clone(),
        viewer_player_id: Some(for_player_id.clone()),
        turn_order: state.turn_order.clone(),
        end_of_round_announced_by: state.end_of_round_announced_by.clone(),

        players: state
            .players
            .iter()
            .map(|p| to_client_player(p, p.id == *for_player_id, state))
            .collect(),

        map: to_client_map(state),
        source: to_client_source(&state.source, &state.players),
        offers: to_client_offers(&state.offers),
        deck_counts: to_client_deck_counts(&state.decks),
        combat: state
            .combat
            .as_ref()
            .map(|c| to_client_combat(c, state, &current_player_id, for_player_id)),
        pvp_combat: state
            .pvp_combat
            .as_deref()
            .map(|pvp| to_client_pvp_combat(pvp, state)),

        wound_pile_count: state.wound_pile_count,
        scenario_id: Some(state.scenario_id.clone()),
        scenario_end_triggered: state.scenario_end_triggered,
        game_ended: state.game_ended,
        concede_allowed,
        winning_player_id: if state.game_ended {
            state.winning_player_id.clone()
        } else {
            None
        },
        final_score_result: if state.game_ended {
            state.final_score_result.clone()
        } else {
            None
        },
        total_rounds: state.scenario_config.total_rounds,
        ambush_variant: state.scenario_config.ambush_variant,
        day_night_sequence: state.scenario_config.day_night_sequence.as_non_standard(),
        round_schedule: (state.scenario_config.total_rounds > 0
            && !matches!(
                state.scenario_config.day_night_sequence,
                DayNightSequence::DarknessIsComing
            ))
        .then(|| {
            (1..=state.scenario_config.total_rounds)
                .map(|r| {
                    state
                        .scenario_config
                        .day_night_sequence
                        .time_of_day_for_round(r)
                })
                .collect()
        }),
        darkness_fallen: state.darkness_fallen,
        portal_closed: state.portal_closed,
        dummy_player: state.dummy_player.as_ref().map(|d| to_client_dummy(d, &state.dummy_player_tactic)),
        volkare: state.volkare.as_ref().map(to_client_volkare),
        volkare_camp: state.volkare_camp.as_ref().map(to_client_volkare_camp),
        volkare_quest: state.volkare_quest.as_ref().map(|vq| ClientVolkareQuestState {
            portal_coord: vq.portal_coord,
            portal_closed: state.portal_closed,
            fearful_unit_slots: state
                .volkare
                .as_ref()
                .map(|v| {
                    v.indecisive_unit_marks
                        .iter()
                        .filter_map(|m| *m)
                        .collect()
                })
                .unwrap_or_default(),
            volkare_won: vq.volkare_won,
        }),
        faction_leaders: state.faction_leaders.values().map(to_client_faction_leader).collect(),
        pending_cooperative_assault: state
            .pending_cooperative_assault
            .as_ref()
            .and_then(|proposal| to_client_cooperative_assault(proposal, state)),
        cooperative_assault: state
            .cooperative_assault
            .as_ref()
            .map(to_client_cooperative_assault_state),
        pending_volkare_coop: state
            .pending_volkare_coop
            .as_ref()
            .and_then(|coop| to_client_volkare_coop_state(coop, state)),
        pursuing_enemies: state
            .pursuing_enemies
            .iter()
            .map(|p| ClientPursuingEnemy {
                id: p.id,
                token_id: p.token_id.clone(),
                enemy_id: p.enemy_id.clone(),
                color: p.color,
                target_player_id: p.target_player_id.clone(),
                coord: p.coord,
                is_flipped: p.is_flipped,
                rampaging_type: p.rampaging_type,
            })
            .collect(),
        pursuit_variant: state.scenario_config.pursuit_variant,
        higher_level_draft: state.scenario_config.higher_level_draft,
        draft_at_start: state.scenario_config.draft_at_start,
        magical_seals: state.magical_seals.clone(),
        ghostly_attacks: state.ghostly_attacks.as_ref().map(|ga| {
            let queued_attacks = ga
                .queued_attacks
                .iter()
                .filter_map(|(&pidx, token_ids)| {
                    to_client_queued_ghostly_attack(state, pidx, token_ids)
                })
                .collect();
            let pending_attack = state
                .pending_ghostly_attack
                .as_ref()
                .filter(|pending| pending.phase == GhostlyAttackPhase::AwaitingResponse)
                .and_then(|pending| {
                    to_client_queued_ghostly_attack(
                        state,
                        pending.target_player_idx,
                        &pending.token_ids,
                    )
                });
            ClientGhostlyAttacksState {
                has_brown_token: ga.brown_token.is_some(),
                has_red_token: ga.red_token.is_some(),
                queued_attacks,
                pending_attack,
            }
        }),
        envy_and_pity: state.scenario_config.variants.envy_and_pity,
        hero_auction: state
            .hero_auction
            .as_ref()
            .map(crate::hero_auction::to_client_hero_auction_state),
        rampage_variant: state.scenario_config.rampage_variant,
        action_upgrades: state.pending_action_upgrades.as_ref().map(|au| {
            ClientActionUpgradesState {
                displayed_aas: au.displayed_aas.clone(),
                remaining_pick_order: au.remaining_pick_order.clone(),
                scores: au.scores.clone(),
            }
        }),
    }
}

fn to_client_queued_ghostly_attack(
    state: &GameState,
    player_idx: usize,
    token_ids: &[mk_types::ids::EnemyTokenId],
) -> Option<ClientQueuedGhostlyAttack> {
    if token_ids.is_empty() {
        return None;
    }
    let player_id = state.players.get(player_idx)?.id.clone();
    let enemy_ids = token_ids
        .iter()
        .map(|tid| mk_types::ids::EnemyId::from(mk_data::enemy_piles::enemy_id_from_token(tid)))
        .collect();
    Some(ClientQueuedGhostlyAttack {
        player_id,
        enemy_ids,
        token_ids: token_ids.to_vec(),
    })
}

fn to_client_pvp_combat(pvp: &PvpCombatState, state: &GameState) -> ClientPvpCombatState {
    let mut unit_stats = BTreeMap::new();
    let (_, blocker_idx) = crate::pvp::pvp_attacker_and_blocker_idx(pvp);
    for owner_idx in [pvp.aggressor_idx, pvp.defender_idx] {
        let Some(owner) = state.players.get(owner_idx) else {
            continue;
        };
        for (unit_idx, unit) in owner.units.iter().enumerate() {
            let effective_armor =
                crate::combat_resolution::pvp_effective_unit_armor(state, owner_idx, unit_idx)
                    .unwrap_or(0);
            let effective_resistances =
                crate::combat_resolution::pvp_effective_unit_resistances(
                    state, owner_idx, unit_idx,
                );
            let damage_cost = if owner_idx == blocker_idx
                && !unit.wounded
                && !unit.used_resistance_this_combat
            {
                pvp.pending_attack.as_ref().and_then(|pa| {
                    crate::combat_resolution::pvp_unit_effective_damage_cost(
                        state,
                        owner_idx,
                        unit_idx,
                        &pa.elements,
                    )
                })
            } else {
                None
            };
            unit_stats.insert(
                unit.instance_id.clone(),
                ClientPvpUnitStats {
                    effective_armor,
                    effective_resistances,
                    damage_cost,
                },
            );
        }
    }
    ClientPvpCombatState {
        aggressor_id: pvp.aggressor_id.clone(),
        defender_id: pvp.defender_id.clone(),
        combat_hex_coord: pvp.combat_hex_coord,
        is_at_fortified_site: pvp.is_at_fortified_site,
        phase: pvp.phase,
        sub_phase: pvp.sub_phase,
        current_attacker_id: pvp.current_attacker_id.clone(),
        defender_attendance: pvp.defender_attendance,
        pending_attack: pvp.pending_attack.clone(),
        swiftness_removed: pvp.swiftness_removed,
        consecutive_passes: pvp.consecutive_passes,
        unit_stats,
    }
}

fn to_client_volkare_coop_state(
    coop: &PendingVolkareCoopState,
    state: &GameState,
) -> Option<ClientVolkareCoopState> {
    let proposer_id = state.players.get(coop.proposer_idx)?.id.clone();
    let player_id = |idx: usize| state.players.get(idx).map(|p| p.id.clone());
    let active_participant_id = coop
        .participants
        .get(coop.active_participant_idx)
        .filter(|p| !p.completed)
        .map(|p| p.player_id.clone());
    Some(ClientVolkareCoopState {
        mode: coop.mode,
        phase: coop.phase,
        volkare_coord: coop.volkare_coord,
        proposer_id,
        proposer_idx: coop.proposer_idx,
        eligible_defender_ids: coop
            .eligible_defender_idxs
            .iter()
            .filter_map(|&idx| player_id(idx))
            .collect(),
        invited_player_ids: coop
            .invited_player_idxs
            .iter()
            .filter_map(|&idx| player_id(idx))
            .collect(),
        distribution: coop.distribution.clone(),
        accepted_player_ids: coop
            .accepted_player_idxs
            .iter()
            .filter_map(|&idx| player_id(idx))
            .collect(),
        shared_die_color: coop.shared_die_color,
        participants: coop
            .participants
            .iter()
            .map(|p| ClientVolkareCoopParticipant {
                player_id: p.player_id.clone(),
                player_idx: p.player_idx,
                elite_count: p.elite_count,
                common_count: p.common_count,
                assigned_troop_token_ids: p.assigned_troop_ids.clone(),
                took_full_turn: p.took_full_turn,
                completed: p.completed,
                succeeded: p.succeeded,
            })
            .collect(),
        active_participant_id,
    })
}

fn to_client_cooperative_assault_state(
    coop: &CooperativeAssaultState,
) -> ClientCooperativeAssaultState {
    let active_participant = coop.participants.get(coop.active_participant_idx);
    ClientCooperativeAssaultState {
        city_coord: coop.city_coord,
        participants: coop.participants.iter().map(|p| p.player_id.clone()).collect(),
        active_participant_id: active_participant
            .filter(|p| !p.completed)
            .map(|p| p.player_id.clone()),
        challenged_rampaging_hexes: active_participant
            .map(|p| p.challenged_rampaging_hexes.clone())
            .filter(|v| !v.is_empty()),
    }
}

fn to_client_cooperative_assault(
    proposal: &CooperativeAssaultProposal,
    state: &GameState,
) -> Option<ClientCooperativeAssaultProposal> {
    let initiator_id = state.players.get(proposal.proposer_idx)?.id.clone();
    let (city_color, secondary_city_color) =
        crate::movement::city_colors_at(state, proposal.hex_coord);

    let (invited_player_idxs, invited_player_ids): (Vec<usize>, Vec<PlayerId>) = proposal
        .invited_player_idxs
        .iter()
        .filter_map(|&idx| state.players.get(idx).map(|p| (idx, p.id.clone())))
        .unzip();

    let (accepted_player_idxs, accepted_player_ids): (Vec<usize>, Vec<PlayerId>) = proposal
        .accepted_player_idxs
        .iter()
        .filter_map(|&idx| state.players.get(idx).map(|p| (idx, p.id.clone())))
        .unzip();

    let distribution = proposal
        .distribution
        .iter()
        .filter_map(|&(player_idx, enemy_count)| {
            state.players.get(player_idx).map(|player| {
                ClientCooperativeDistributionEntry {
                    player_id: player.id.clone(),
                    player_idx,
                    enemy_count,
                }
            })
        })
        .collect();

    Some(ClientCooperativeAssaultProposal {
        initiator_id,
        initiator_idx: proposal.proposer_idx,
        hex_coord: proposal.hex_coord,
        city_color,
        secondary_city_color,
        invited_player_ids,
        invited_player_idxs,
        distribution,
        accepted_player_ids,
        accepted_player_idxs,
    })
}

// =============================================================================
// Current player resolution
// =============================================================================

fn resolve_current_player_id(state: &GameState) -> PlayerId {
    crate::legal_actions::active_player_id(state)
        .cloned()
        .unwrap_or_else(|| PlayerId::from(""))
}

// =============================================================================
// Player filtering
// =============================================================================

fn to_client_player(player: &PlayerState, is_self: bool, state: &GameState) -> ClientPlayer {
    let hand_count = player.hand.len();
    let hand = if is_self {
        player.hand.clone()
    } else {
        Vec::new()
    };
    let site_interaction_blocked_by_reputation = is_self
        && state
            .players
            .iter()
            .position(|p| p.id == player.id)
            .is_some_and(|idx| crate::commerce::site_interaction_blocked_by_reputation(state, idx));

    ClientPlayer {
        id: player.id.clone(),
        hero: player.hero,
        team: player.team,
        position: player.position,

        fame: player.fame,
        relic_pieces: state.scenario_config.destroyed_cities.then_some(player.relic_pieces),
        level: player.level,
        reputation: player.reputation,
        armor: player.armor,
        hand_limit: player.hand_limit,
        command_tokens: player.command_tokens,

        hand,
        hand_count,
        deck_count: player.deck.len(),
        discard_count: player.discard.len(),
        play_area: player.play_area.clone(),
        drafted_aa_cards: if is_self {
            player.drafted_aa_cards.clone()
        } else {
            Vec::new()
        },
        drafted_aa_count: player.drafted_aa_cards.len(),

        units: player
            .units
            .iter()
            .map(|u| ClientPlayerUnit {
                instance_id: u.instance_id.clone(),
                unit_id: u.unit_id.clone(),
                level: u.level,
                state: u.state,
                wounded: u.wounded,
                wound_count: u.wound_count(),
                mana_token: u.mana_token.as_ref().map(|t| t.color),
            })
            .collect(),
        attached_banners: player
            .attached_banners
            .iter()
            .map(|b| {
                // Banner of Command sits face down over its unit while Spent and face up while Ready.
                let is_used_this_round =
                    if b.banner_id.as_str() == mk_data::cards::CARD_BANNER_OF_COMMAND {
                        player
                            .units
                            .iter()
                            .find(|u| u.instance_id == b.unit_instance_id)
                            .is_some_and(|u| u.state == UnitState::Spent)
                    } else {
                        b.is_used_this_round
                    };
                BannerAttachment {
                    banner_id: b.banner_id.clone(),
                    unit_instance_id: b.unit_instance_id.clone(),
                    is_used_this_round,
                }
            })
            .collect(),
        bonds_of_loyalty_unit_instance_id: player.bonds_of_loyalty_unit_instance_id.clone(),

        skills: player.skills.clone(),

        crystals: player.crystals,
        mana_tokens: player
            .pure_mana
            .iter()
            .map(|t| ClientManaToken { color: t.color })
            .collect(),
        kept_enemy_tokens: player.kept_enemy_tokens.to_vec(),
        faction_tokens: player
            .faction_tokens
            .iter()
            .map(|t| ClientFactionToken {
                token_id: t.token_id.clone(),
                acquired_this_turn: t.acquired_this_turn,
            })
            .collect(),

        move_points: player.move_points,
        influence_points: player.influence_points,
        healing_points: player.healing_points,

        combat_accumulator: ClientCombatAccumulator {
            attack: crate::combat_resolution::unspent_attack(&player.combat_accumulator),
            block: player.combat_accumulator.block,
            block_elements: player.combat_accumulator.block_elements,
        },

        selected_tactic: player.selected_tactic.clone(),
        tactic_flipped: player.flags.contains(PlayerFlags::TACTIC_FLIPPED),
        stolen_mana_die: player.tactic_state.stored_mana_die.as_ref().map(|d| {
            ClientStolenDie {
                die_id: d.die_id.clone(),
                color: d.color,
                is_used: player.tactic_state.mana_steal_used_this_turn.then_some(true),
            }
        }),

        has_moved_this_turn: player.flags.contains(PlayerFlags::HAS_MOVED_THIS_TURN),
        has_taken_action_this_turn: player
            .flags
            .contains(PlayerFlags::HAS_TAKEN_ACTION_THIS_TURN),
        has_combatted_this_turn: player
            .flags
            .contains(PlayerFlags::HAS_COMBATTED_THIS_TURN),
        used_mana_from_source: player.flags.contains(PlayerFlags::USED_MANA_FROM_SOURCE),
        played_card_from_hand_this_turn: player
            .flags
            .contains(PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN),
        is_resting: player.flags.contains(PlayerFlags::IS_RESTING),
        knocked_out: player.flags.contains(PlayerFlags::KNOCKED_OUT),
        is_interacting: player.flags.contains(PlayerFlags::IS_INTERACTING),
        reputation_bonus_applied_this_turn: player
            .flags
            .contains(PlayerFlags::REPUTATION_BONUS_APPLIED_THIS_TURN),
        site_interaction_blocked_by_reputation,
        recruit_discounts: crate::commerce::active_recruit_discounts(state, &player.id)
            .into_iter()
            .map(|(_, discount, reputation_change)| ClientRecruitDiscount {
                discount,
                reputation_change,
            })
            .collect(),
        round_order_token_flipped: player
            .flags
            .contains(PlayerFlags::ROUND_ORDER_TOKEN_FLIPPED),
        eliminated: player.flags.contains(PlayerFlags::ELIMINATED),

        pending: player
            .pending
            .active
            .as_ref()
            .map(|active| to_client_pending(active, player, is_self, state)),
        maze_entry: if is_self {
            player.maze_entry.clone()
        } else {
            None
        },
    }
}

// =============================================================================
// Pending state description
// =============================================================================

fn to_client_pending(
    active: &ActivePending,
    player: &PlayerState,
    is_self: bool,
    state: &GameState,
) -> ClientPendingInfo {
    let kind = pending_kind(active).to_string();
    let label = crate::choice_description::pending_label_for_viewer(active, is_self).to_string();
    let options = if is_self {
        let description = crate::choice_description::describe_pending(active, player, state);
        if description.transport_payload.is_empty() {
            description.options.into_iter().map(|option| option.label).collect()
        } else {
            description.transport_payload
        }
    } else {
        Vec::new()
    };
    let selected = if is_self {
        match active {
            ActivePending::SubsetSelection(ss) => ss.selected.clone(),
            _ => Vec::new(),
        }
    } else {
        Vec::new()
    };
    let level_up_data = if is_self {
        match active {
            ActivePending::LevelUpReward(reward) => Some(ClientLevelUpData {
                level: reward.level,
                drawn_skills: reward.drawn_skills.to_vec(),
                common_pool_skills: state.offers.common_skills.clone(),
            }),
            _ => None,
        }
    } else {
        None
    };
    let higher_level_draft_data = if is_self {
        match active {
            ActivePending::HigherLevelDraft(draft) => Some(ClientHigherLevelDraftData {
                starting_level: draft.starting_level,
                influence_remaining: draft.influence_remaining,
                free_aas_remaining: draft.free_aas_remaining,
                drawn_aas: draft.drawn_aas.clone(),
                drawn_unit_costs: draft
                    .drawn_units
                    .iter()
                    .map(|uid| {
                        mk_data::units::get_unit(uid.as_str())
                            .map(|def| def.influence_cost)
                            .unwrap_or(0)
                    })
                    .collect(),
                drawn_units: draft.drawn_units.clone(),
                drawn_spells: draft.drawn_spells.clone(),
                drawn_artifacts: draft.drawn_artifacts.clone(),
            }),
            _ => None,
        }
    } else {
        None
    };
    let action_upgrades_data = if is_self {
        match active {
            ActivePending::ActionUpgrades(pending) => Some(ClientActionUpgradesData {
                phase: pending.phase,
                throwable_cards: pending.throwable_cards.clone(),
                selected_aa_index: pending.selected_aa_index,
            }),
            _ => None,
        }
    } else {
        None
    };
    let card_ids = pending_card_ids(active, player, is_self, state);
    let skill_ids = pending_skill_ids(active, is_self);
    let phase = pending_phase(active, is_self);
    let pvp_target_picker = pending_pvp_target_picker(active, player, is_self, state);
    let keep_count = if is_self {
        match active {
            ActivePending::ArtifactSelection(sel) => Some(sel.keep_count),
            _ => None,
        }
    } else {
        None
    };
    ClientPendingInfo {
        kind,
        label,
        options,
        selected,
        level_up_data,
        higher_level_draft_data,
        action_upgrades_data,
        card_ids,
        skill_ids,
        phase,
        pvp_target_picker,
        keep_count,
    }
}

fn pvp_unit_display_label(unit: &PlayerUnit) -> String {
    mk_data::units::get_unit(unit.unit_id.as_str())
        .map(|def| def.name.to_string())
        .unwrap_or_else(|| unit.unit_id.to_string())
}

fn pvp_target_option_from_id(
    choice_index: usize,
    target_id: &str,
    opponent: &PlayerState,
) -> ClientPvpTargetOption {
    if let Some(unit) = opponent
        .units
        .iter()
        .find(|u| u.instance_id.as_str() == target_id)
    {
        ClientPvpTargetOption {
            choice_index,
            unit_instance_id: Some(unit.instance_id.clone()),
            is_opponent_attack: false,
            is_done: false,
            label: pvp_unit_display_label(unit),
        }
    } else {
        ClientPvpTargetOption {
            choice_index,
            unit_instance_id: None,
            is_opponent_attack: true,
            is_done: false,
            label: "Opponent Attack".to_string(),
        }
    }
}

fn pvp_excluded_units_by_resistance(
    state: &GameState,
    opp_idx: usize,
    candidates: impl IntoIterator<Item = UnitInstanceId>,
    eligible_ids: &[&str],
    excluded_resistance: Option<ResistanceElement>,
) -> Vec<UnitInstanceId> {
    let Some(excluded) = excluded_resistance else {
        return Vec::new();
    };
    let opponent = &state.players[opp_idx];
    let mut result = Vec::new();
    for uid in candidates {
        if eligible_ids.contains(&uid.as_str()) || result.contains(&uid) {
            continue;
        }
        if opponent
            .units
            .iter()
            .any(|u| u.instance_id == uid && u.wounded)
        {
            continue;
        }
        if crate::pvp::pvp_unit_has_excluded_resistance(state, opp_idx, &uid, Some(excluded))
            == Some(true)
        {
            result.push(uid);
        }
    }
    result
}

/// Expose owner-only structured target picker metadata during PvP combat.
fn pending_pvp_target_picker(
    active: &ActivePending,
    player: &PlayerState,
    is_self: bool,
    state: &GameState,
) -> Option<ClientPvpTargetPickerData> {
    if !is_self {
        return None;
    }
    let pvp = state.pvp_combat.as_deref()?;
    let player_idx = state.players.iter().position(|p| p.id == player.id)?;
    let opp_idx = crate::pvp::pvp_opponent_idx(pvp, player_idx)?;
    let opponent = &state.players[opp_idx];

    match active {
        ActivePending::SelectCombatEnemy {
            card_id,
            unit_mana_cost,
            eligible_enemy_ids,
            template,
            ..
        } => {
            let excluded_resistance = crate::pvp::pvp_effective_exclude_resistance(
                card_id.as_ref().map(CardId::as_str),
                *unit_mana_cost,
                template.exclude_resistance,
            );
            let uses_contributions = template.skip_attack
                || template.defeat_if_blocked
                || template.nullify_all_attack_abilities;
            let candidate_ids: Vec<UnitInstanceId> = if uses_contributions {
                pvp.pending_attack
                    .as_ref()
                    .map(|pa| {
                        pa.contributions
                            .iter()
                            .filter(|c| !c.prevented)
                            .map(|c| c.unit_instance_id.clone())
                            .collect()
                    })
                    .unwrap_or_default()
            } else {
                opponent
                    .units
                    .iter()
                    .filter(|u| !u.wounded)
                    .map(|u| u.instance_id.clone())
                    .collect()
            };
            let eligible_refs: Vec<&str> =
                eligible_enemy_ids.iter().map(String::as_str).collect();
            let excluded_unit_ids = pvp_excluded_units_by_resistance(
                state,
                opp_idx,
                candidate_ids,
                &eligible_refs,
                excluded_resistance,
            );
            let options = eligible_enemy_ids
                .iter()
                .enumerate()
                .map(|(idx, id)| pvp_target_option_from_id(idx, id, opponent))
                .collect();
            Some(ClientPvpTargetPickerData {
                kind: ClientPvpTargetPickerKind::SelectCombatEnemy,
                excluded_resistance,
                excluded_unit_ids,
                armor_reduction: None,
                targets_so_far: None,
                options,
            })
        }
        ActivePending::Choice(PendingChoice {
            resolution:
                ChoiceResolution::KnowYourPreyTarget {
                    eligible_enemy_ids, ..
                },
            ..
        }) => Some(ClientPvpTargetPickerData {
            kind: ClientPvpTargetPickerKind::KnowYourPreyTarget,
            excluded_resistance: None,
            excluded_unit_ids: Vec::new(),
            armor_reduction: None,
            targets_so_far: None,
            options: eligible_enemy_ids
                .iter()
                .enumerate()
                .map(|(idx, id)| pvp_target_option_from_id(idx, id, opponent))
                .collect(),
        }),
        ActivePending::Choice(PendingChoice {
            resolution:
                ChoiceResolution::PvpBlockEffectTarget {
                    kind,
                    eligible_unit_ids,
                    candidate_unit_ids,
                    ..
                },
            ..
        }) => {
            let (picker_kind, excluded_resistance, armor_reduction) = match kind {
                PvpBlockEffectTargetKind::BurningShieldWound => (
                    ClientPvpTargetPickerKind::BurningShieldWound,
                    Some(ResistanceElement::Fire),
                    None,
                ),
                PvpBlockEffectTargetKind::ShieldBashArmor { excess } => (
                    ClientPvpTargetPickerKind::ShieldBashArmor,
                    Some(ResistanceElement::Ice),
                    Some(*excess),
                ),
            };
            let candidate_ids: Vec<UnitInstanceId> = if !candidate_unit_ids.is_empty() {
                candidate_unit_ids.clone()
            } else {
                opponent
                    .units
                    .iter()
                    .filter(|u| !u.wounded)
                    .map(|u| u.instance_id.clone())
                    .collect()
            };
            let eligible_refs: Vec<&str> =
                eligible_unit_ids.iter().map(|u| u.as_str()).collect();
            let excluded_unit_ids = pvp_excluded_units_by_resistance(
                state,
                opp_idx,
                candidate_ids,
                &eligible_refs,
                excluded_resistance,
            );
            let options = eligible_unit_ids
                .iter()
                .enumerate()
                .map(|(idx, uid)| pvp_target_option_from_id(idx, uid.as_str(), opponent))
                .collect();
            Some(ClientPvpTargetPickerData {
                kind: picker_kind,
                excluded_resistance,
                excluded_unit_ids,
                armor_reduction,
                targets_so_far: None,
                options,
            })
        }
        ActivePending::Choice(PendingChoice {
            resolution:
                ChoiceResolution::WingsOfNightTarget {
                    eligible_enemy_ids,
                    targets_so_far,
                },
            ..
        })
        | ActivePending::Choice(PendingChoice {
            resolution:
                ChoiceResolution::BannerOfFearTarget {
                    eligible_enemy_ids,
                    targets_so_far,
                    ..
                },
            ..
        }) => {
            let kind = match &active {
                ActivePending::Choice(PendingChoice {
                    resolution: ChoiceResolution::BannerOfFearTarget { .. },
                    ..
                }) => ClientPvpTargetPickerKind::BannerOfFearTarget,
                _ => ClientPvpTargetPickerKind::WingsOfNightTarget,
            };
            let mut options = Vec::with_capacity(eligible_enemy_ids.len() + 1);
            let offset = if *targets_so_far > 0 {
                options.push(ClientPvpTargetOption {
                    choice_index: 0,
                    unit_instance_id: None,
                    is_opponent_attack: false,
                    is_done: true,
                    label: "Done".to_string(),
                });
                1
            } else {
                0
            };
            for (idx, id) in eligible_enemy_ids.iter().enumerate() {
                options.push(pvp_target_option_from_id(idx + offset, id, opponent));
            }
            Some(ClientPvpTargetPickerData {
                kind,
                excluded_resistance: None,
                excluded_unit_ids: Vec::new(),
                armor_reduction: None,
                targets_so_far: Some(*targets_so_far),
                options,
            })
        }
        ActivePending::Choice(PendingChoice {
            resolution:
                ChoiceResolution::PossessEnemyTarget {
                    eligible_enemy_ids, ..
                },
            ..
        }) => Some(ClientPvpTargetPickerData {
            kind: ClientPvpTargetPickerKind::PossessEnemyTarget,
            excluded_resistance: None,
            excluded_unit_ids: Vec::new(),
            armor_reduction: None,
            targets_so_far: None,
            options: eligible_enemy_ids
                .iter()
                .enumerate()
                .map(|(idx, id)| pvp_target_option_from_id(idx, id, opponent))
                .collect(),
        }),
        _ => None,
    }
}

/// Expose card IDs for pendings that require the client to show a card selection UI.
fn pending_card_ids(
    active: &ActivePending,
    player: &PlayerState,
    is_self: bool,
    state: &GameState,
) -> Vec<CardId> {
    match active {
        ActivePending::Meditation(med) => match med.phase {
            mk_types::pending::MeditationPhase::SelectCards => player.discard.clone(),
            mk_types::pending::MeditationPhase::PlaceCards if is_self => {
                med.selected_card_ids.clone()
            }
            mk_types::pending::MeditationPhase::PlaceCards => Vec::new(),
        },
        ActivePending::CardEndTurnEffect(pending)
            if is_self
                && matches!(
                    pending.effect,
                    mk_types::effect::CardEndTurnEffect::OfferDiscardReclaim { .. }
                ) =>
        {
            player.hand.clone()
        }
        ActivePending::CardEndTurnEffect(pending)
            if is_self
                && matches!(
                    pending.effect,
                    mk_types::effect::CardEndTurnEffect::OfferDeckPlacement { .. }
                ) =>
        {
            vec![pending.source_card_id.clone()]
        }
        ActivePending::TacticDecision(td) => {
            use mk_types::pending::PendingTacticDecision;
            match td {
                PendingTacticDecision::Preparation { deck_snapshot } if is_self => {
                    deck_snapshot.clone()
                }
                _ => Vec::new(),
            }
        }
        ActivePending::Training(t) if is_self => match t.phase {
            mk_types::pending::BookOfWisdomPhase::SelectCard => player.hand.clone(),
            mk_types::pending::BookOfWisdomPhase::SelectFromOffer => {
                t.available_offer_cards.to_vec()
            }
        },
        ActivePending::BookOfWisdom(bow) if is_self => match bow.phase {
            mk_types::pending::BookOfWisdomPhase::SelectCard => player.hand.clone(),
            mk_types::pending::BookOfWisdomPhase::SelectFromOffer => {
                bow.available_offer_cards.to_vec()
            }
        },
        ActivePending::TomeOfAllSpells(tome) if is_self => match tome.phase {
            TomeOfAllSpellsPhase::SelectCard => player.hand.clone(),
            TomeOfAllSpellsPhase::SelectSpell => tome.available_spells.clone(),
        },
        ActivePending::ArtifactSelection(sel) if is_self => sel.choices.to_vec(),
        ActivePending::InitialAaDraft if is_self => state
            .players
            .iter()
            .position(|p| p.id == player.id)
            .and_then(|idx| {
                state
                    .initial_aa_draft
                    .as_ref()
                    .and_then(|d| d.hands.get(idx))
                    .cloned()
            })
            .unwrap_or_default(),
        ActivePending::DraftedAaDeckInsert if is_self => player.drafted_aa_cards.clone(),
        _ => Vec::new(),
    }
}

/// Expose skill IDs for pendings that select a skill by index (owner-only).
fn pending_skill_ids(active: &ActivePending, is_self: bool) -> Vec<SkillId> {
    match active {
        ActivePending::CircletOfProficiency(circlet) if is_self => {
            circlet.available_skills.clone()
        }
        _ => Vec::new(),
    }
}

/// Expose phase identifiers for multi-phase pendings whose index domain changes by phase.
fn pending_phase(active: &ActivePending, is_self: bool) -> Option<String> {
    if !is_self {
        return None;
    }
    match active {
        ActivePending::TomeOfAllSpells(tome) => Some(
            match tome.phase {
                TomeOfAllSpellsPhase::SelectCard => PENDING_PHASE_SELECT_CARD,
                TomeOfAllSpellsPhase::SelectSpell => PENDING_PHASE_SELECT_SPELL,
            }
            .to_string(),
        ),
        ActivePending::TerrainCostReduction(tcr) => Some(
            match tcr.mode {
                TerrainCostReductionMode::Hex => PENDING_PHASE_HEX_COST_REDUCTION,
                TerrainCostReductionMode::Terrain => PENDING_PHASE_TERRAIN_COST_REDUCTION,
            }
            .to_string(),
        ),
        _ => None,
    }
}

fn pending_kind(active: &ActivePending) -> &'static str {
    match active {
        ActivePending::Choice(_) => "choice",
        ActivePending::DiscardForBonus(_) => "discard_for_bonus",
        ActivePending::Decompose(_) => "decompose",
        ActivePending::MaximalEffect(_) => "maximal_effect",
        ActivePending::BookOfWisdom(_) => "book_of_wisdom",
        ActivePending::Training(_) => "training",
        ActivePending::TacticDecision(_) => "tactic_decision",
        ActivePending::LevelUpReward(_) => "level_up_reward",
        ActivePending::DeepMineChoice { .. } => "deep_mine_choice",
        ActivePending::GladeWoundChoice => "glade_wound_choice",
        ActivePending::PityWoundChoice => "pity_wound_choice",
        ActivePending::BannerProtectionChoice => "banner_protection",
        ActivePending::SourceOpeningDieChoice { .. } => PENDING_KIND_SOURCE_OPENING_DIE_CHOICE,
        ActivePending::SourceOpeningReroll { .. } => "source_opening_reroll",
        ActivePending::Meditation(_) => "meditation",
        ActivePending::PlunderDecision => "plunder_decision",
        ActivePending::VolkareAttack(_) => PENDING_KIND_VOLKARE_ATTACK,
        ActivePending::GhostlyAttack(_) => PENDING_KIND_GHOSTLY_ATTACK,
        ActivePending::UnitMaintenance(_) => "unit_maintenance",
        ActivePending::TerrainCostReduction(_) => "terrain_cost_reduction",
        ActivePending::CardEndTurnEffect(pending) => match pending.effect {
            mk_types::effect::CardEndTurnEffect::OfferDiscardReclaim { .. } => "crystal_joy_reclaim",
            mk_types::effect::CardEndTurnEffect::OfferDeckPlacement { .. } => "card_end_turn_effect",
        },
        ActivePending::UnitAbilityChoice { .. } => "unit_ability_choice",
        ActivePending::SubsetSelection(ss) => subset_selection_kind_label(&ss.kind),
        ActivePending::SelectCombatEnemy { .. } => "select_combat_enemy",
        ActivePending::SiteRewardChoice { .. } => "site_reward_choice",
        ActivePending::TomeOfAllSpells(_) => "tome_of_all_spells",
        ActivePending::CircletOfProficiency(_) => "circlet_of_proficiency",
        ActivePending::ArtifactSelection(_) => "artifact_selection",
        ActivePending::CrystalRollColorChoice { .. } => "crystal_roll_color",
        ActivePending::CrystalChoice { .. } => PENDING_KIND_CRYSTAL_CHOICE,
        ActivePending::ChallengeRampagingSelection(_) => {
            PENDING_KIND_CHALLENGE_RAMPAGING_SELECTION
        }
        ActivePending::PursuitMoveChoice(_) => "pursuit_move_choice",
        ActivePending::ControlOverOffers { .. } => PENDING_KIND_CONTROL_OVER_OFFERS,
        ActivePending::SelectSecretSiteHex(_) => PENDING_KIND_SELECT_SECRET_SITE_HEX,
        ActivePending::HigherLevelDraft(_) => PENDING_KIND_HIGHER_LEVEL_DRAFT,
        ActivePending::ActionUpgrades(_) => PENDING_KIND_ACTION_UPGRADES,
        ActivePending::FreeExplore { .. } => PENDING_KIND_FREE_EXPLORE,
        ActivePending::InitialAaDraft => PENDING_KIND_INITIAL_AA_DRAFT,
        ActivePending::DraftedAaDeckInsert => PENDING_KIND_DRAFTED_AA_DECK_INSERT,
    }
}

// =============================================================================
// Map filtering
// =============================================================================

pub(crate) fn to_client_hex_enemy(enemy: &HexEnemy) -> ClientHexEnemy {
    ClientHexEnemy {
        color: enemy.color,
        is_revealed: enemy.is_revealed,
        token_id: if enemy.is_revealed {
            Some(enemy.token_id.clone())
        } else {
            None
        },
    }
}

fn to_client_map(state: &GameState) -> ClientMapState {
    let map = &state.map;
    ClientMapState {
        hexes: map
            .hexes
            .values()
            .map(|hex| {
                let key = format!("{},{}", hex.coord.q, hex.coord.r);
                let overlay_tile = map.overlay_tiles.get(&key).map(|o| o.overlay_type);
                let value = ClientHexState {
                    coord: hex.coord,
                    terrain: hex.terrain,
                    tile_id: hex.tile_id,
                    site: hex.site.as_ref().map(|s| {
                        let site_type = overlay_tile
                            .map(mk_data::sites::overlay_site_type)
                            .unwrap_or(s.site_type);
                        let destroyed = state.scenario_config.is_destroyed_city(site_type);
                        let (partner_city_color, partner_coord) = if site_type == SiteType::City && !destroyed {
                            match crate::movement::megapolis_hexes(state, hex.coord) {
                                Some((left, right)) => {
                                    let (c0, c1) = crate::movement::city_colors_at(state, left);
                                    if hex.coord == left {
                                        (c1, Some(right))
                                    } else {
                                        (c0, Some(left))
                                    }
                                }
                                None => (None, None),
                            }
                        } else {
                            (None, None)
                        };
                        ClientSite {
                            is_destroyed: destroyed.then_some(true),
                            requires_liberation: map.liberation_sites.contains_key(&key).then_some(true),
                            is_sealed: map
                                .liberation_sites
                                .get(&key)
                                .and_then(|l| l.requires_sealing.then_some(l.sealed_by.is_some())),
                            site_type,
                            owner: s.owner.clone(),
                            is_conquered: s.is_conquered,
                            is_burned: s.is_burned,
                            is_secret: s.is_secret,
                            city_color: s.city_color,
                            partner_city_color,
                            partner_coord,
                            city_level: (site_type == SiteType::City && !destroyed)
                                .then(|| crate::movement::city_level_at(state, hex.coord)),
                            mine_color: s.mine_color,
                            maze_paths: map
                                .maze_path_shields
                                .get(&key)
                                .cloned()
                                .unwrap_or_default(),
                        }
                    }),
                    rampaging_enemies: hex.rampaging_enemies.to_vec(),
                    enemies: hex.enemies.iter().map(to_client_hex_enemy).collect(),
                    ruins_token: hex.ruins_token.as_ref().map(|rt| ClientRuinsToken {
                        is_revealed: rt.is_revealed,
                        token_id: if rt.is_revealed {
                            Some(rt.token_id.clone())
                        } else {
                            None
                        },
                    }),
                    shield_tokens: hex.shield_tokens.clone(),
                    overlay_tile,
                    has_ambush: ((!hex.rampaging_enemies.is_empty()
                        && hex
                            .enemies
                            .iter()
                            .any(|e| crate::movement::hex_enemy_has_ambush(state, hex, e)))
                        || state.pursuing_enemies.iter().any(|p| {
                            p.coord == hex.coord
                                && crate::movement::pursuing_enemy_has_ambush(state, p)
                        }))
                    .then_some(true),
                };
                (key, value)
            })
            .collect(),

        tiles: map
            .tiles
            .iter()
            .map(|t| ClientTilePlacement {
                center_coord: t.center_coord,
                revealed: t.revealed,
                tile_id: if t.revealed {
                    Some(t.tile_id)
                } else {
                    None
                },
                rotation: if t.revealed { t.rotation } else { 0 },
            })
            .collect(),

        tile_slots: map
            .tile_slots
            .iter()
            .map(|(key, s)| {
                (
                    key.clone(),
                    ClientTileSlot {
                        coord: s.coord,
                        row: s.row,
                        filled: s.filled,
                    },
                )
            })
            .collect(),

        walls: map.walls.iter().copied().collect(),
    }
}

// =============================================================================
// Mana source filtering
// =============================================================================

fn to_client_source(source: &ManaSource, players: &[PlayerState]) -> ClientManaSource {
    ClientManaSource {
        dice: source
            .dice
            .iter()
            .map(|die| {
                let is_stolen = players.iter().any(|p| {
                    p.tactic_state
                        .stored_mana_die
                        .as_ref()
                        .is_some_and(|d| d.die_id == die.id)
                });
                ClientSourceDie {
                    id: die.id.clone(),
                    color: die.color,
                    is_depleted: die.is_depleted,
                    taken_by_player_id: die.taken_by_player_id.clone(),
                    is_stolen_by_tactic: is_stolen,
                }
            })
            .collect(),
    }
}

// =============================================================================
// Offers & decks
// =============================================================================

fn to_client_offers(offers: &GameOffers) -> ClientOffers {
    ClientOffers {
        units: offers.units.to_vec(),
        advanced_actions: offers.advanced_actions.clone(),
        spells: offers.spells.clone(),
        monastery_advanced_actions: offers.monastery_advanced_actions.clone(),
    }
}

fn to_client_deck_counts(decks: &GameDecks) -> ClientDeckCounts {
    ClientDeckCounts {
        spells: decks.spell_deck.len(),
        advanced_actions: decks.advanced_action_deck.len(),
        artifacts: crate::setup::available_artifact_count(decks),
        units: decks.unit_deck.len() + decks.elite_unit_deck.len(),
    }
}

// =============================================================================
// Combat filtering
// =============================================================================

fn to_client_combat(
    combat: &CombatState,
    state: &GameState,
    current_player_id: &PlayerId,
    for_player_id: &PlayerId,
) -> ClientCombatState {
    let active_player = state
        .players
        .iter()
        .find(|player| player.id == *current_player_id);

    let declared_attack = combat.declared_attack_targets.as_ref().and_then(|targets| {
        let attack_type = combat.declared_attack_type?;
        let player = active_player?;
        crate::combat_resolution::evaluate_attack(state, player, targets, attack_type)
    });
    let declared_attack_armor_needed = declared_attack
        .as_ref()
        .map(|evaluation| evaluation.result.total_armor);
    let declared_attack_levels_reduced = declared_attack.as_ref().and_then(|evaluation| {
        evaluation
            .leader_outcomes
            .first()
            .map(|outcome| outcome.levels_reduced())
    });

    let pending_damage_enemy_id = if combat.phase == CombatPhase::AssignDamage {
        crate::combat_resolution::locked_unassigned_attack(
            combat,
            current_player_id,
            &state.active_modifiers,
        )
        .or_else(|| {
            crate::combat_resolution::unassigned_attacks(
                combat,
                current_player_id,
                &state.active_modifiers,
            )
            .next()
        })
        .and_then(|(enemy_index, _, _)| combat.enemies.get(enemy_index))
        .map(|enemy| enemy.instance_id.clone())
    } else {
        None
    };

    let eligible_attack_targets = match active_player.and_then(|p| p.pending.active.as_ref()) {
        Some(ActivePending::SubsetSelection(ss)) => match &ss.kind {
            SubsetSelectionKind::AttackTargets {
                eligible_instance_ids,
                ..
            } => Some(eligible_instance_ids.clone()),
            _ => None,
        },
        None if active_player.is_some() && combat.declared_attack_targets.is_none() => {
            let attack_type = match combat.phase {
                CombatPhase::RangedSiege => Some(CombatType::Siege),
                CombatPhase::Attack => Some(CombatType::Melee),
                _ => None,
            };
            attack_type.map(|at| {
                crate::legal_actions::combat::eligible_attack_targets(
                    combat,
                    at,
                    &state.active_modifiers,
                    Some(current_player_id.as_str()),
                )
            })
        }
        _ => None,
    };

    let disallowed_unit_instance_ids = active_player.and_then(|player| {
        let ids: Vec<UnitInstanceId> = player
            .units
            .iter()
            .filter(|u| {
                !crate::combat_resolution::is_unit_allowed_in_combat(
                    combat,
                    player,
                    u.instance_id.as_str(),
                )
            })
            .map(|u| u.instance_id.clone())
            .collect();
        (!ids.is_empty()).then_some(ids)
    });

    ClientCombatState {
        phase: combat.phase,
        enemies: combat
            .enemies
            .iter()
            .enumerate()
            .filter(|(_, e)| !e.is_summoner_hidden)
            .map(|(engine_index, e)| {
                hydrate_combat_enemy(combat, state, engine_index, e, current_player_id)
            })
            .collect(),
        wounds_this_combat: combat.wounds_this_combat,
        fame_gained: combat.fame_gained,
        is_at_fortified_site: combat.is_at_fortified_site,
        is_wall_fortified: combat.is_wall_fortified,
        declared_attack_targets: combat.declared_attack_targets.clone(),
        declared_attack_type: combat.declared_attack_type,
        declared_attack_armor_needed,
        declared_attack_levels_reduced,
        pending_damage_enemy_id,
        eligible_attack_targets,
        is_combat_won: combat.is_won(),
        is_ghostly_attack: combat.combat_context == CombatContext::GhostlyAttack,
        units_allowed: combat.units_allowed,
        allowed_unit_instance_id: combat.allowed_unit_instance_id.clone(),
        disallowed_unit_instance_ids,
        cooperative_participants: (!combat.cooperative_participants.is_empty())
            .then(|| combat.cooperative_participants.clone()),
        active_cooperative_participant_id: combat
            .active_cooperative_participant_idx
            .and_then(|idx| combat.cooperative_participants.get(idx))
            .cloned(),
        enemy_assignments: combat.enemy_assignments.clone(),
        interactive_combat: combat.interactive_combat.as_ref().map(|ic| {
            let can_see_color = ic.reveal_status == InteractiveCombatRevealStatus::Revealed
                || *for_player_id == ic.overseer_id;
            ClientInteractiveCombatState {
                overseer_id: ic.overseer_id.clone(),
                target_enemy_instance_id: ic.target_enemy_instance_id.clone(),
                reveal_status: ic.reveal_status,
                selected_color: can_see_color.then_some(ic.selected_color).flatten(),
            }
        }),
    }
}

fn client_attacks(attacks: &[mk_data::enemies::EnemyAttack]) -> Vec<ClientEnemyAttack> {
    attacks
        .iter()
        .map(|a| ClientEnemyAttack {
            damage: a.damage,
            element: a.element,
            ability: a.ability,
        })
        .collect()
}

fn to_client_faction_leader(leader: &FactionLeaderState) -> ClientFactionLeaderState {
    let id = leader_id_for_faction(leader.faction);
    let profile = |level| get_faction_leader_level_stats(id, level)
        .expect("setup and snapshot loading validate printed leader levels");
    // A defeated leader has no marker; show its starting dial rather than an empty profile.
    let stats = profile(if leader.current_level == 0 { leader.initial_level } else { leader.current_level });
    let rim = &profile(leader.initial_level).accompanying;
    let def = &stats.enemy_def;
    ClientFactionLeaderState {
        leader_id: id.into(),
        faction: leader.faction,
        initial_level: leader.initial_level,
        current_level: leader.current_level,
        marked_levels: leader.marked_levels.clone(),
        position: leader.position,
        defeated: leader.defeated,
        armor: def.armor,
        armor_elusive: def.armor_elusive,
        fame_per_level: def.fame,
        resistances: def.resistances.to_vec(),
        abilities: def.abilities.to_vec(),
        accompanying_enemies: [
            (EnemyColor::Green, rim.green),
            (EnemyColor::Brown, rim.brown),
            (EnemyColor::Red, rim.red),
        ]
        .into_iter()
        .flat_map(|(color, count)| std::iter::repeat_n(color, usize::from(count)))
        .collect(),
        attacks: client_attacks(stats.attacks),
        summons: stats.summons.to_vec(),
    }
}

fn hydrate_combat_enemy(
    combat: &CombatState,
    state: &GameState,
    engine_index: usize,
    enemy: &CombatEnemy,
    current_player_id: &PlayerId,
) -> ClientCombatEnemy {
    let def = crate::combat_resolution::enemy_definition(enemy);
    let leader = match enemy.origin {
        CombatEnemyOrigin::FactionLeader { level, .. } =>
            get_faction_leader_level_stats(enemy.enemy_id.as_str(), level),
        _ => None,
    };
    let armor = def.map(|d| d.armor).unwrap_or(0);
    let acting_player_id = if combat.enemy_assignments.is_some() {
        state
            .players
            .iter()
            .find(|p| crate::combat_resolution::player_faces_enemy(combat, p.id.as_str(), enemy))
            .map(|p| &p.id)
            .unwrap_or(current_player_id)
    } else {
        current_player_id
    };
    let effective_armor = def
        .map(|d| {
            crate::combat_resolution::effective_enemy_armor(
                combat,
                enemy,
                d,
                &state.active_modifiers,
                acting_player_id,
                0,
            )
        })
        .unwrap_or(armor);

    let effective_resistances = def.map(|d| {
        d.resistances
            .iter()
            .copied()
            .filter(|&resist| {
                crate::combat_resolution::enemy_has_resistance(
                    &state.active_modifiers,
                    enemy,
                    resist,
                    Some(acting_player_id),
                )
            })
            .collect()
    });

    let attacks_damage_remaining = match def {
        Some(d) if combat.phase == CombatPhase::AssignDamage => (0..mk_data::enemies::attack_count(d))
            .map(|attack_index| {
                let attack = crate::combat_resolution::effective_enemy_attack(
                    combat,
                    enemy,
                    d,
                    attack_index,
                    &state.active_modifiers,
                    acting_player_id,
                );
                ClientEnemyAttackDamage {
                    total_damage: attack.damage_to_target(),
                    remaining_damage: crate::combat_resolution::unassigned_attack_damage(
                        combat,
                        enemy,
                        attack_index,
                        &attack,
                        acting_player_id,
                        &state.active_modifiers,
                    ),
                    element: attack.element,
                    is_brutal: attack.is_brutal,
                    is_poison: attack.is_poison,
                    is_paralyze: attack.is_paralyze,
                }
            })
            .collect(),
        _ => Vec::new(),
    };

    ClientCombatEnemy {
        instance_id: enemy.instance_id.clone(),
        enemy_id: enemy.enemy_id.clone(),
        engine_index: Some(engine_index),

        name: def.map(|d| d.name.to_string()).unwrap_or_else(|| "???".into()),
        color: def.map(|d| d.color).unwrap_or(EnemyColor::Brown),
        faction: def.and_then(|d| d.faction),
        attack: def.map(|d| d.attack).unwrap_or(0),
        attack_element: def.map(|d| d.attack_element).unwrap_or(Element::Physical),
        armor,
        effective_armor,
        fame: {
            let mut fame = def.map(|d| d.fame).unwrap_or(0);
            if let Some(ic) = combat.interactive_combat.as_ref() {
                if enemy.instance_id == ic.target_enemy_instance_id
                    && ic.reveal_status == InteractiveCombatRevealStatus::Revealed
                    && ic.grants_fame_bonus()
                {
                    fame += 1;
                }
            }
            fame
        },
        resistances: def
            .map(|d| d.resistances.to_vec())
            .unwrap_or_default(),
        effective_resistances,
        abilities: def.map(|d| d.abilities.to_vec()).unwrap_or_default(),
        attacks: def.and_then(|d| d.attacks.map(client_attacks)),
        attacks_damage_remaining,

        is_blocked: enemy.is_blocked,
        is_defeated: enemy.is_defeated,
        is_volkare: enemy.is_volkare(),
        is_faction_leader: enemy.is_faction_leader(),
        leader_level: leader.map(|stats| stats.level),
        summons: leader.map(|stats| stats.summons.to_vec()).unwrap_or_default(),
    }
}

// =============================================================================
// Dummy player
// =============================================================================

fn to_client_dummy(dummy: &DummyPlayer, tactic_id: &Option<TacticId>) -> ClientDummyPlayer {
    ClientDummyPlayer {
        hero: dummy.hero,
        deck_count: dummy.deck.len(),
        discard_count: dummy.discard.len(),
        tactic_id: tactic_id.clone(),
    }
}

fn to_client_volkare_camp(camp: &VolkareCampState) -> ClientVolkareCampState {
    ClientVolkareCampState {
        coord: camp.coord,
        level: camp.level,
        is_conquered: camp.is_conquered,
        pursued_hexes: camp.pursued_hexes.clone(),
    }
}

fn to_client_volkare(volkare: &VolkareState) -> ClientVolkareState {
    ClientVolkareState {
        position: volkare.position,
        movement_mode: volkare.movement_mode,
        mana_die: volkare.mana_die,
        selected_tactic: volkare.selected_tactic.clone(),
        round_order_token_flipped: volkare.round_order_token_flipped,
        is_defeated: volkare.is_defeated,
        army: volkare
            .army
            .as_ref()
            .map(crate::volkare_army::to_client_volkare_army),
        deed_deck_count: volkare.deed_deck.len(),
        deed_discard: volkare.deed_discard.clone(),
        indecisive_unit_marks: volkare.indecisive_unit_marks.clone(),
        slowdown_kills: volkare.slowdown_kills,
    }
}

// =============================================================================
// Tests
// =============================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use mk_data::cards::{
        CARD_BANNER_OF_COMMAND, CARD_BOOK_OF_WISDOM, CARD_CRYSTAL_MASTERY, CARD_FIREBALL,
        CARD_FLAME_WALL, CARD_GOLDEN_GRAIL, CARD_IMPROVISATION, CARD_MARCH,
        CARD_POWER_OF_CRYSTALS, CARD_RAGE, CARD_RUBY_RING, CARD_SWIFTNESS, CARD_TRAINING,
        CARD_WOUND,
    };
    use crate::setup::{create_solo_game, create_two_player_game};

    #[test]
    fn basic_client_state_creation() {
        let state = create_solo_game(42, Hero::Arythea);
        let player_id = state.players[0].id.clone();
        let client = to_client_state(&state, &player_id);

        assert_eq!(client.phase, GamePhase::Round);
        assert_eq!(client.time_of_day, TimeOfDay::Day);
        assert_eq!(client.round, 1);
        assert_eq!(client.players.len(), 1);
        assert_eq!(client.current_player_id, player_id);
    }

    #[test]
    fn self_hand_visible() {
        let state = create_solo_game(42, Hero::Arythea);
        let player_id = state.players[0].id.clone();
        let client = to_client_state(&state, &player_id);

        let player = &client.players[0];
        assert!(!player.hand.is_empty());
        assert_eq!(player.hand.len(), player.hand_count);
        assert_eq!(player.hand_count, state.players[0].hand.len());
    }

    #[test]
    fn other_player_hand_hidden() {
        let state = create_solo_game(42, Hero::Arythea);
        // Ask for a non-existent player's view
        let fake_id = PlayerId::from("other_player");
        let client = to_client_state(&state, &fake_id);

        let player = &client.players[0];
        assert!(player.hand.is_empty(), "other player's hand should be empty");
        assert!(player.hand_count > 0, "hand_count should still show count");
    }

    #[test]
    fn deck_counts_correct() {
        let state = create_solo_game(42, Hero::Arythea);
        let player_id = state.players[0].id.clone();
        let client = to_client_state(&state, &player_id);

        let player = &client.players[0];
        assert_eq!(player.deck_count, state.players[0].deck.len());
        assert_eq!(player.discard_count, state.players[0].discard.len());
    }

    #[test]
    fn deck_counts_artifact_lazy_init_preloaded_and_exhausted() {
        // Fresh game before lazy initialization reports the full Artifact deck count.
        let mut state = create_solo_game(42, Hero::Arythea);
        let player_id = state.players[0].id.clone();
        assert!(!state.decks.artifact_deck_initialized);
        assert!(state.decks.artifact_deck.is_empty());
        let client = to_client_state(&state, &player_id);
        assert_eq!(client.deck_counts.artifacts, mk_data::cards::ARTIFACT_IDS.len());

        // Preloaded non-empty deck (uninitialized flag) preserves the exact preloaded count.
        state.decks.artifact_deck = vec![
            CardId::from(CARD_GOLDEN_GRAIL),
            CardId::from(CARD_RUBY_RING),
        ];
        let preloaded = to_client_state(&state, &player_id);
        assert_eq!(preloaded.deck_counts.artifacts, 2);

        // Exhausted initialized deck reports 0.
        state.decks.artifact_deck_initialized = true;
        state.decks.artifact_deck.clear();
        let exhausted = to_client_state(&state, &player_id);
        assert_eq!(exhausted.deck_counts.artifacts, 0);
    }

    #[test]
    fn map_tiles_filtered() {
        let state = create_solo_game(42, Hero::Arythea);
        let player_id = state.players[0].id.clone();
        let client = to_client_state(&state, &player_id);

        // Starting tile should be revealed
        assert!(!client.map.tiles.is_empty());
        let first_tile = &client.map.tiles[0];
        assert!(first_tile.revealed);
        assert!(first_tile.tile_id.is_some());
    }

    #[test]
    fn source_dice_present() {
        let state = create_solo_game(42, Hero::Arythea);
        let player_id = state.players[0].id.clone();
        let client = to_client_state(&state, &player_id);

        // Solo: 1 player + 2 = 3 dice
        assert_eq!(client.source.dice.len(), 3);
    }

    #[test]
    fn offers_present() {
        let state = create_solo_game(42, Hero::Arythea);
        let player_id = state.players[0].id.clone();
        let client = to_client_state(&state, &player_id);

        assert_eq!(client.offers.advanced_actions.len(), 3);
        assert_eq!(client.offers.spells.len(), 3);
        assert!(client.offers.monastery_advanced_actions.is_empty());
    }

    #[test]
    fn combat_state_none_without_combat() {
        let state = create_solo_game(42, Hero::Arythea);
        let player_id = state.players[0].id.clone();
        let client = to_client_state(&state, &player_id);

        assert!(client.combat.is_none());
    }

    #[test]
    fn flags_extracted() {
        let state = create_solo_game(42, Hero::Arythea);
        let player_id = state.players[0].id.clone();
        let client = to_client_state(&state, &player_id);

        let player = &client.players[0];
        assert!(!player.knocked_out);
        assert!(!player.is_resting);
        assert!(!player.has_moved_this_turn);
    }

    #[test]
    fn no_pending_at_start() {
        let state = create_solo_game(42, Hero::Arythea);
        let player_id = state.players[0].id.clone();
        let client = to_client_state(&state, &player_id);

        assert!(client.players[0].pending.is_none());
    }

    #[test]
    fn serializes_to_json() {
        let state = create_solo_game(42, Hero::Arythea);
        let player_id = state.players[0].id.clone();
        let client = to_client_state(&state, &player_id);

        let value = serde_json::to_value(&client).expect("should serialize to JSON");
        assert_eq!(value["offers"]["monasteryAdvancedActions"], serde_json::json!([]));
        // Round-trip
        let round_tripped: ClientGameState =
            serde_json::from_value(value).expect("should deserialize from JSON");
        assert!(round_tripped.offers.monastery_advanced_actions.is_empty());
    }

    #[test]
    fn monastery_advanced_actions_projected_on_reveal_and_purchase() {
        use crate::action_pipeline::apply_legal_action;
        use crate::movement::{calculate_tile_placement, execute_explore};
        use crate::undo::UndoStack;
        use mk_types::hex::{HexCoord, HexDirection};
        use mk_types::legal_action::LegalAction;

        let mut state = create_solo_game(42, Hero::Arythea);
        state.round_phase = RoundPhase::PlayerTurns;
        state.players[0].move_points = 10;
        state.players[0].position = Some(HexCoord::new(1, -1));
        state.map.tile_deck.countryside = vec![TileId::Countryside5, TileId::Countryside7];
        state.decks.advanced_action_deck = vec![
            CardId::from(CARD_CRYSTAL_MASTERY),
            CardId::from(CARD_POWER_OF_CRYSTALS),
        ];

        let player_id = state.players[0].id.clone();
        let opponent_id = PlayerId::from("other_player");
        assert!(
            to_client_state(&state, &player_id)
                .offers
                .monastery_advanced_actions
                .is_empty()
        );

        // Reveal first Monastery tile (Countryside 5)
        let east_center = calculate_tile_placement(HexCoord::new(0, 0), HexDirection::E);
        execute_explore(&mut state, 0, east_center).expect("first monastery explore must succeed");

        let expected_after_first = vec![CardId::from(CARD_CRYSTAL_MASTERY)];
        let client_after_first = to_client_state(&state, &player_id);
        assert_eq!(client_after_first.offers.monastery_advanced_actions, expected_after_first);
        // Offers are visible to all players, not just the active explorer.
        let opponent_after_first = to_client_state(&state, &opponent_id);
        assert_eq!(opponent_after_first.offers.monastery_advanced_actions, expected_after_first);

        // Reveal second Monastery tile (Countryside 7)
        let ne_center = calculate_tile_placement(HexCoord::new(0, 0), HexDirection::NE);
        execute_explore(&mut state, 0, ne_center).expect("second monastery explore must succeed");

        let expected_after_second = vec![
            CardId::from(CARD_CRYSTAL_MASTERY),
            CardId::from(CARD_POWER_OF_CRYSTALS),
        ];
        let client_after_second = to_client_state(&state, &player_id);
        assert_eq!(client_after_second.offers.monastery_advanced_actions, expected_after_second);

        // Wire JSON camelCase serialization, round-trip, and required-field enforcement (no serde(default))
        let json = serde_json::to_value(&client_after_second).expect("serialize client state");
        assert_eq!(
            json["offers"]["monasteryAdvancedActions"],
            serde_json::json!([CARD_CRYSTAL_MASTERY, CARD_POWER_OF_CRYSTALS])
        );
        let decoded: ClientGameState =
            serde_json::from_value(json.clone()).expect("deserialize client state");
        assert_eq!(decoded.offers.monastery_advanced_actions, expected_after_second);

        let mut legacy_offers_json = json["offers"].clone();
        legacy_offers_json
            .as_object_mut()
            .unwrap()
            .remove("monasteryAdvancedActions");
        assert!(
            serde_json::from_value::<ClientOffers>(legacy_offers_json).is_err(),
            "ClientOffers must reject snapshots missing monasteryAdvancedActions"
        );

        // Purchase slot 0 at the revealed Monastery -> slot 1 shifts to index 0
        let monastery_coord = state
            .map
            .hexes
            .values()
            .find(|hex| {
                hex.site
                    .as_ref()
                    .is_some_and(|site| site.site_type == SiteType::Monastery)
            })
            .expect("revealed monastery hex must exist")
            .coord;
        state.players[0].position = Some(monastery_coord);
        state.players[0].influence_points = 6;
        state.players[0].flags.insert(PlayerFlags::IS_INTERACTING);

        let epoch = state.action_epoch;
        let mut undo = UndoStack::new();
        apply_legal_action(
            &mut state,
            &mut undo,
            0,
            &LegalAction::LearnAdvancedAction {
                card_id: CardId::from(CARD_CRYSTAL_MASTERY),
                offer_index: 0,
            },
            epoch,
        )
        .expect("LearnAdvancedAction must succeed");

        let client_after_buy = to_client_state(&state, &player_id);
        assert_eq!(
            client_after_buy.offers.monastery_advanced_actions,
            vec![CardId::from(CARD_POWER_OF_CRYSTALS)]
        );
    }

    #[test]
    fn artifact_selection_exposes_choices_only_to_self() {
        let mut state = create_solo_game(42, Hero::Arythea);
        let mut choices = arrayvec::ArrayVec::new();
        choices.push(CardId::from(CARD_BANNER_OF_COMMAND));
        choices.push(CardId::from("ring_of_flame"));
        state.players[0].pending.active = Some(ActivePending::ArtifactSelection(
            mk_types::pending::PendingArtifactSelection {
                choices,
                keep_count: 1,
            },
        ));

        let self_id = state.players[0].id.clone();
        let self_view = to_client_state(&state, &self_id);
        let self_pending = self_view.players[0].pending.as_ref().unwrap();
        assert_eq!(self_pending.kind, "artifact_selection");
        assert_eq!(self_pending.card_ids.len(), 2);

        let other_view = to_client_state(&state, &PlayerId::from("other_player"));
        let other_pending = other_view.players[0].pending.as_ref().unwrap();
        assert_eq!(other_pending.kind, "artifact_selection");
        assert!(
            other_pending.card_ids.is_empty(),
            "Opponent should not see private artifact selection card IDs"
        );
    }

    #[test]
    fn artifact_selection_projects_keep_count_and_plural_label() {
        let mut state = create_solo_game(42, Hero::Arythea);
        let mut choices = arrayvec::ArrayVec::new();
        choices.push(CardId::from(CARD_BANNER_OF_COMMAND));
        choices.push(CardId::from(CARD_GOLDEN_GRAIL));
        choices.push(CardId::from(CARD_RUBY_RING));
        state.players[0].pending.active = Some(ActivePending::ArtifactSelection(
            mk_types::pending::PendingArtifactSelection {
                choices,
                keep_count: 2,
            },
        ));

        let self_id = state.players[0].id.clone();
        let self_view = to_client_state(&state, &self_id);
        let self_pending = self_view.players[0].pending.as_ref().unwrap();
        assert_eq!(self_pending.label, "Select 2 artifacts to keep");
        assert_eq!(self_pending.card_ids.len(), 3);
        assert_eq!(self_pending.keep_count, Some(2));

        let other_view = to_client_state(&state, &PlayerId::from("other_player"));
        let other_pending = other_view.players[0].pending.as_ref().unwrap();
        assert_eq!(other_pending.label, "Select 2 artifacts to keep");
        assert!(other_pending.card_ids.is_empty());
        assert_eq!(other_pending.keep_count, None);

        // After picking one, remaining keep_count=1 reverts to singular label.
        let mut remaining_choices = arrayvec::ArrayVec::new();
        remaining_choices.push(CardId::from(CARD_GOLDEN_GRAIL));
        remaining_choices.push(CardId::from(CARD_RUBY_RING));
        state.players[0].pending.active = Some(ActivePending::ArtifactSelection(
            mk_types::pending::PendingArtifactSelection {
                choices: remaining_choices,
                keep_count: 1,
            },
        ));
        let step2_view = to_client_state(&state, &self_id);
        let step2_pending = step2_view.players[0].pending.as_ref().unwrap();
        assert_eq!(step2_pending.label, "Select artifact to keep");
        assert_eq!(step2_pending.keep_count, Some(1));
    }

    #[test]
    fn volkare_attack_options_match_the_remaining_decisions_for_the_defender() {
        use mk_types::legal_action::{LegalAction, VolkareAttackDecision};
        use mk_types::pending::PendingVolkareAttackChoice;

        let mut state = create_two_player_game(42, Hero::Arythea, Hero::Tovak);
        state.players[1].pending.active = Some(ActivePending::VolkareAttack(
            PendingVolkareAttackChoice {
                can_flee: true,
                token_already_flipped: true,
            },
        ));
        let defender = &state.players[1];
        let owner_view = to_client_state(&state, &defender.id);
        let prompt = owner_view.players[1].pending.as_ref().unwrap();
        assert_eq!(prompt.kind, PENDING_KIND_VOLKARE_ATTACK);
        assert_eq!(prompt.options, ["Face Volkare (Limited)", "Flee"]);
        let active = defender.pending.active.as_ref().unwrap();
        assert_eq!(
            crate::choice_identity::option_action_identity(active, defender, 1),
            Some(LegalAction::ResolveVolkareAttack {
                decision: VolkareAttackDecision::Flee,
            })
        );
        let other_view = to_client_state(&state, &state.players[0].id);
        assert!(other_view.players[1].pending.as_ref().unwrap().options.is_empty());
    }

    #[test]
    fn pending_discard_options_redacted_for_opponent() {
        let mut state = create_solo_game(42, Hero::Arythea);
        state.players[0].pending.active = Some(ActivePending::Choice(
            mk_types::pending::PendingChoice {
                card_id: Some(CardId::from(CARD_IMPROVISATION)),
                skill_id: None,
                unit_instance_id: None,
                options: vec![mk_types::effect::CardEffect::Noop; 2],
                continuation: Vec::new(),
                movement_bonus_applied: false,
                resolution: mk_types::pending::ChoiceResolution::DiscardThenContinue {
                    eligible_indices: vec![0, 1],
                    destination: mk_types::enums::HandCardDestination::Discard,
                },
            },
        ));

        let self_id = state.players[0].id.clone();
        let self_view = to_client_state(&state, &self_id);
        let self_pending = self_view.players[0].pending.as_ref().unwrap();
        assert_eq!(self_pending.options.len(), 2);

        let other_view = to_client_state(&state, &PlayerId::from("other_player"));
        let other_pending = other_view.players[0].pending.as_ref().unwrap();
        assert!(
            other_pending.options.is_empty(),
            "Opponent should not see private hand card names in pending.options"
        );
    }

    #[test]
    fn mandatory_pending_choices_expose_owner_options_and_redact_for_opponent() {
        let mut state = create_solo_game(42, Hero::Arythea);
        let self_id = state.players[0].id.clone();
        let other_id = PlayerId::from("other_player");

        // 1. Banner of Protection
        state.players[0].wounds_received_this_turn.hand = 2;
        state.players[0].pending.active = Some(ActivePending::BannerProtectionChoice);
        let self_view = to_client_state(&state, &self_id);
        let self_pending = self_view.players[0].pending.as_ref().unwrap();
        assert_eq!(self_pending.kind, "banner_protection");
        assert_eq!(self_pending.options.len(), 2);
        let other_view = to_client_state(&state, &other_id);
        assert!(other_view.players[0].pending.as_ref().unwrap().options.is_empty());

        // 2. Training (SelectCard + SelectFromOffer)
        state.players[0].hand = vec![CardId::from(CARD_WOUND), CardId::from(CARD_MARCH)];
        state.players[0].pending.active = Some(ActivePending::Training(
            mk_types::pending::PendingTraining {
                source_card_id: CardId::from(CARD_TRAINING),
                mode: mk_types::pending::EffectMode::Basic,
                phase: mk_types::pending::BookOfWisdomPhase::SelectCard,
                thrown_card_color: None,
                available_offer_cards: arrayvec::ArrayVec::new(),
            },
        ));
        let self_view = to_client_state(&state, &self_id);
        let self_pending = self_view.players[0].pending.as_ref().unwrap();
        assert_eq!(self_pending.kind, "training");
        assert_eq!(self_pending.card_ids, vec![CardId::from(CARD_WOUND), CardId::from(CARD_MARCH)]);
        assert_eq!(self_pending.options.len(), 2);
        let other_view = to_client_state(&state, &other_id);
        let other_pending = other_view.players[0].pending.as_ref().unwrap();
        assert!(other_pending.card_ids.is_empty());
        assert!(other_pending.options.is_empty());

        // 3. Book of Wisdom (SelectFromOffer)
        let mut offer_cards = arrayvec::ArrayVec::new();
        offer_cards.push(CardId::from(CARD_FIREBALL));
        offer_cards.push(CardId::from(CARD_FLAME_WALL));
        state.players[0].pending.active = Some(ActivePending::BookOfWisdom(
            mk_types::pending::PendingBookOfWisdom {
                source_card_id: CardId::from(CARD_BOOK_OF_WISDOM),
                mode: mk_types::pending::EffectMode::Powered,
                phase: mk_types::pending::BookOfWisdomPhase::SelectFromOffer,
                thrown_card_color: Some(BasicManaColor::Red),
                available_offer_cards: offer_cards,
            },
        ));
        let self_view = to_client_state(&state, &self_id);
        let self_pending = self_view.players[0].pending.as_ref().unwrap();
        assert_eq!(self_pending.kind, "book_of_wisdom");
        assert_eq!(
            self_pending.card_ids,
            vec![CardId::from(CARD_FIREBALL), CardId::from(CARD_FLAME_WALL)]
        );
        assert_eq!(self_pending.options.len(), 2);
        let other_view = to_client_state(&state, &other_id);
        let other_pending = other_view.players[0].pending.as_ref().unwrap();
        assert!(other_pending.card_ids.is_empty());
        assert!(other_pending.options.is_empty());

        // 4. Mana Search subset selection
        state.players[0].pending.active = Some(ActivePending::SubsetSelection(
            mk_types::pending::SubsetSelectionState {
                kind: mk_types::pending::SubsetSelectionKind::ManaSearch {
                    rerollable_die_indices: vec![0, 2],
                },
                pool_size: 2,
                max_selections: 2,
                min_selections: 1,
                selected: vec![0],
            },
        ));
        let self_view = to_client_state(&state, &self_id);
        let self_pending = self_view.players[0].pending.as_ref().unwrap();
        assert_eq!(self_pending.kind, "mana_search");
        assert_eq!(self_pending.options.len(), 2);
        assert_eq!(self_pending.selected, vec![0]);
        let other_view = to_client_state(&state, &other_id);
        let other_pending = other_view.players[0].pending.as_ref().unwrap();
        assert!(other_pending.options.is_empty());
        assert!(other_pending.selected.is_empty());

        // 5. Meditation (PlaceCards): selected_card_ids is hidden from other viewers
        state.players[0].discard = vec![
            CardId::from(CARD_MARCH),
            CardId::from(CARD_RAGE),
            CardId::from(CARD_SWIFTNESS),
        ];
        state.players[0].pending.active = Some(ActivePending::Meditation(
            mk_types::pending::PendingMeditation {
                version: mk_types::pending::EffectMode::Basic,
                phase: mk_types::pending::MeditationPhase::PlaceCards,
                selected_card_ids: vec![CardId::from(CARD_RAGE), CardId::from(CARD_SWIFTNESS)],
                selected_discard_indices: vec![1, 2],
            },
        ));
        let self_view = to_client_state(&state, &self_id);
        let self_pending = self_view.players[0].pending.as_ref().unwrap();
        assert_eq!(self_pending.kind, "meditation");
        assert_eq!(
            self_pending.card_ids,
            vec![CardId::from(CARD_RAGE), CardId::from(CARD_SWIFTNESS)]
        );
        let other_view = to_client_state(&state, &other_id);
        let other_pending = other_view.players[0].pending.as_ref().unwrap();
        assert!(other_pending.card_ids.is_empty());
        assert!(other_pending.options.is_empty());
    }

    #[test]
    fn cooperative_assault_proposal_omitted_when_none_and_projected_without_leaks() {
        use mk_types::ids::EnemyTokenId;

        const PLAYER_2_ID: &str = "player_2";
        const HIDDEN_ENEMY_TOKEN: &str = "alchemists_1";
        const GUARDSMEN_TOKEN: &str = "guardsmen_1";
        const PROWLERS_TOKEN: &str = "prowlers_1";

        let mut state = create_two_player_game(42, Hero::Arythea, Hero::Tovak);
        let mut p2 = state.players[1].clone();
        p2.id = PlayerId::from(PLAYER_2_ID);
        p2.hero = Hero::Goldyx;
        p2.hand = vec![CardId::from(CARD_SWIFTNESS)];
        state.players.push(p2);
        state.turn_order.push(PlayerId::from(PLAYER_2_ID));
        state.players[0].hand = vec![CardId::from(CARD_MARCH)];
        state.players[1].hand = vec![CardId::from(CARD_RAGE)];

        // Omitted on wire when None
        let none_view = to_client_state(&state, &state.players[0].id);
        assert!(none_view.pending_cooperative_assault.is_none());
        let none_json = serde_json::to_value(&none_view).unwrap();
        assert!(none_json.get("pendingCooperativeAssault").is_none());

        // Set up an unconquered Blue City with an unrevealed enemy token and a pending proposal
        let city_coord = mk_types::hex::HexCoord::new(2, 0);
        let mut city_enemies = arrayvec::ArrayVec::new();
        city_enemies.push(HexEnemy {
            token_id: EnemyTokenId::from(HIDDEN_ENEMY_TOKEN),
            color: EnemyColor::Violet,
            is_revealed: false,
        });
        city_enemies.push(HexEnemy {
            token_id: EnemyTokenId::from(GUARDSMEN_TOKEN),
            color: EnemyColor::Gray,
            is_revealed: true,
        });
        city_enemies.push(HexEnemy {
            token_id: EnemyTokenId::from(PROWLERS_TOKEN),
            color: EnemyColor::Gray,
            is_revealed: true,
        });
        state.map.hexes.insert(
            city_coord.key(),
            HexState {
                coord: city_coord,
                terrain: Terrain::Plains,
                tile_id: TileId::Core6BlueCity,
                site: Some(Site {
                    site_type: SiteType::City,
                    owner: None,
                    is_conquered: false,
                    is_burned: false,
                    is_secret: false,
                    city_color: Some(BasicManaColor::Blue),
                    mine_color: None,
                    deep_mine_colors: None,
                }),
                rampaging_enemies: arrayvec::ArrayVec::new(),
                enemies: city_enemies,
                ruins_token: None,
                shield_tokens: Vec::new(),
            },
        );
        state.pending_cooperative_assault = Some(CooperativeAssaultProposal {
            target: Default::default(),
            proposer_idx: 0,
            hex_coord: city_coord,
            invited_player_idxs: vec![1, 2],
            distribution: vec![(0, 1), (1, 1), (2, 1)],
            accepted_player_idxs: vec![1],
        });

        for (viewer_idx, expected_visible_card) in [
            (0, CARD_MARCH),
            (1, CARD_RAGE),
            (2, CARD_SWIFTNESS),
        ] {
            let viewer_id = state.players[viewer_idx].id.clone();
            let view = to_client_state(&state, &viewer_id);
            let proposal = view
                .pending_cooperative_assault
                .as_ref()
                .expect("pending_cooperative_assault must be projected");
            assert_eq!(proposal.initiator_id, state.players[0].id);
            assert_eq!(proposal.initiator_idx, 0);
            assert_eq!(proposal.hex_coord, city_coord);
            assert_eq!(proposal.city_color, Some(BasicManaColor::Blue));
            assert_eq!(
                proposal.invited_player_ids,
                vec![state.players[1].id.clone(), state.players[2].id.clone()]
            );
            assert_eq!(proposal.invited_player_idxs, vec![1, 2]);
            assert_eq!(proposal.accepted_player_ids, vec![state.players[1].id.clone()]);
            assert_eq!(proposal.accepted_player_idxs, vec![1]);
            assert_eq!(
                proposal.distribution,
                vec![
                    ClientCooperativeDistributionEntry {
                        player_id: state.players[0].id.clone(),
                        player_idx: 0,
                        enemy_count: 1,
                    },
                    ClientCooperativeDistributionEntry {
                        player_id: state.players[1].id.clone(),
                        player_idx: 1,
                        enemy_count: 1,
                    },
                    ClientCooperativeDistributionEntry {
                        player_id: state.players[2].id.clone(),
                        player_idx: 2,
                        enemy_count: 1,
                    },
                ]
            );

            // Private hands of other players and unrevealed enemy tokens remain redacted
            for (idx, client_player) in view.players.iter().enumerate() {
                if idx == viewer_idx {
                    assert_eq!(client_player.hand, vec![CardId::from(expected_visible_card)]);
                } else {
                    assert!(client_player.hand.is_empty());
                }
            }
            let serialized = serde_json::to_string(&view).unwrap();
            assert!(!serialized.contains(HIDDEN_ENEMY_TOKEN));
        }

        // Missing hex gracefully omits cityColor without panicking
        state.map.hexes.remove(&city_coord.key());
        let missing_hex_view = to_client_state(&state, &state.players[0].id);
        assert_eq!(
            missing_hex_view
                .pending_cooperative_assault
                .as_ref()
                .and_then(|p| p.city_color),
            None
        );

        // Out-of-bounds proposer index yields None gracefully without panicking
        state.pending_cooperative_assault = Some(CooperativeAssaultProposal {
            target: Default::default(),
            proposer_idx: 99,
            hex_coord: city_coord,
            invited_player_idxs: vec![1],
            distribution: vec![(99, 1), (1, 1)],
            accepted_player_idxs: vec![],
        });
        let invalid_proposer_view = to_client_state(&state, &state.players[0].id);
        assert!(invalid_proposer_view.pending_cooperative_assault.is_none());
    }

    #[test]
    fn cooperative_assault_projection_skips_unknown_player_indices() {
        const UNKNOWN_PLAYER_IDX: usize = 9;
        let mut state = create_two_player_game(42, Hero::Arythea, Hero::Tovak);
        state.pending_cooperative_assault = Some(CooperativeAssaultProposal {
            target: Default::default(),
            proposer_idx: 0,
            hex_coord: mk_types::hex::HexCoord::new(5, 5),
            invited_player_idxs: vec![UNKNOWN_PLAYER_IDX, 1],
            distribution: vec![(0, 2), (UNKNOWN_PLAYER_IDX, 3), (1, 1)],
            accepted_player_idxs: vec![UNKNOWN_PLAYER_IDX, 1],
        });

        let proposer_id = state.players[0].id.clone();
        let invitee_id = state.players[1].id.clone();
        let proposal = to_client_state(&state, &proposer_id)
            .pending_cooperative_assault
            .expect("a proposal with a valid proposer must be projected");

        assert_eq!(proposal.invited_player_idxs, vec![1]);
        assert_eq!(proposal.invited_player_ids, vec![invitee_id.clone()]);
        assert_eq!(proposal.accepted_player_idxs, vec![1]);
        assert_eq!(proposal.accepted_player_ids, vec![invitee_id.clone()]);
        assert_eq!(
            proposal.distribution,
            vec![
                ClientCooperativeDistributionEntry {
                    player_id: proposer_id,
                    player_idx: 0,
                    enemy_count: 2,
                },
                ClientCooperativeDistributionEntry {
                    player_id: invitee_id,
                    player_idx: 1,
                    enemy_count: 1,
                },
            ]
        );
    }

    #[test]
    fn client_map_serializes_hex_shield_tokens_in_chronological_order() {
        let mut state = create_two_player_game(42, Hero::Arythea, Hero::Tovak);
        let p0 = state.players[0].id.clone();
        let p1 = state.players[1].id.clone();
        let city_coord = mk_types::hex::HexCoord::new(5, 5);
        state.map.hexes.insert(
            city_coord.key(),
            HexState {
                coord: city_coord,
                terrain: Terrain::Plains,
                tile_id: TileId::StartingA,
                site: Some(Site {
                    site_type: SiteType::City,
                    owner: Some(p1.clone()),
                    is_conquered: true,
                    is_burned: false,
                    is_secret: false,
                    city_color: Some(BasicManaColor::Blue),
                    mine_color: None,
                    deep_mine_colors: None,
                }),
                rampaging_enemies: arrayvec::ArrayVec::new(),
                enemies: arrayvec::ArrayVec::new(),
                ruins_token: None,
                shield_tokens: vec![p1.clone(), p0.clone(), p1.clone()],
            },
        );

        let client = to_client_state(&state, &p0);
        let client_hex = client.map.hexes.get("5,5").expect("city hex present");
        assert_eq!(
            client_hex.shield_tokens,
            vec![p1.clone(), p0.clone(), p1.clone()]
        );

        let json: serde_json::Value = serde_json::to_value(&client).unwrap();
        assert_eq!(
            json["map"]["hexes"]["5,5"]["shieldTokens"],
            serde_json::json!([p1.as_str(), p0.as_str(), p1.as_str()])
        );
    }

    #[test]
    fn to_client_state_exposes_final_score_and_winner_only_after_game_end() {
        let mut state = crate::setup::create_two_player_game(42, Hero::Arythea, Hero::Tovak);
        state.scenario_config = mk_data::scenarios::full_conquest_2p();
        let p0 = state.players[0].id.clone();

        // Mid-game: winningPlayerId is null and finalScoreResult is omitted from JSON
        let mid_client = to_client_state(&state, &p0);
        assert!(!mid_client.game_ended);
        assert!(mid_client.winning_player_id.is_none());
        assert!(mid_client.final_score_result.is_none());
        let mid_json = serde_json::to_value(&mid_client).unwrap();
        assert_eq!(mid_json["winningPlayerId"], serde_json::Value::Null);
        assert!(
            mid_json.get("finalScoreResult").is_none(),
            "finalScoreResult must be omitted while game is in progress"
        );

        // Sole winner at game end
        state.players[0].fame = 25;
        state.players[1].fame = 10;
        let result = crate::scoring::calculate_final_scores(&state);
        assert!(!result.is_tied);
        state.game_ended = true;
        state.phase = GamePhase::End;
        state.winning_player_id = Some(p0.clone());
        state.final_score_result = Some(result);

        let win_client = to_client_state(&state, &p0);
        assert_eq!(win_client.winning_player_id, Some(p0.clone()));
        assert!(win_client.final_score_result.is_some());
        let win_json = serde_json::to_value(&win_client).unwrap();
        assert_eq!(win_json["winningPlayerId"], serde_json::json!(p0.as_str()));
        let fsr = &win_json["finalScoreResult"];
        assert_eq!(fsr["isTied"], serde_json::json!(false));
        assert_eq!(fsr["objectiveCompleted"], serde_json::json!(false));
        assert_eq!(fsr["config"]["baseScoreMode"], serde_json::json!("individual_fame"));
        assert!(fsr["playerResults"].is_array());
        let p0_score = &fsr["playerResults"][0];
        assert_eq!(p0_score["playerId"], serde_json::json!(p0.as_str()));
        assert_eq!(p0_score["baseScore"], serde_json::json!(25));
        assert!(p0_score["totalScore"].is_i64());
        assert_eq!(
            p0_score["moduleResults"][0]["moduleType"],
            serde_json::json!("city_conquest")
        );

        // Tied winners at game end -> winningPlayerId is null, isTied is true
        state.players[1].fame = 25;
        let tied_result = crate::scoring::calculate_final_scores(&state);
        assert!(tied_result.is_tied);
        state.winning_player_id = None;
        state.final_score_result = Some(tied_result);

        let tied_client = to_client_state(&state, &p0);
        assert!(tied_client.winning_player_id.is_none());
        let tied_json = serde_json::to_value(&tied_client).unwrap();
        assert_eq!(tied_json["winningPlayerId"], serde_json::Value::Null);
        assert_eq!(tied_json["finalScoreResult"]["isTied"], serde_json::json!(true));
    }

    #[test]
    fn to_client_state_exposes_round_order_token_flipped() {
        let mut state = crate::setup::create_two_player_game(42, Hero::Arythea, Hero::Tovak);
        let p0 = state.players[0].id.clone();
        state.players[1]
            .flags
            .insert(PlayerFlags::ROUND_ORDER_TOKEN_FLIPPED);

        let client = to_client_state(&state, &p0);
        assert!(!client.players[0].round_order_token_flipped);
        assert!(client.players[1].round_order_token_flipped);

        let json = serde_json::to_value(&client).unwrap();
        assert_eq!(
            json["players"][0]["roundOrderTokenFlipped"],
            serde_json::json!(false)
        );
        assert_eq!(
            json["players"][1]["roundOrderTokenFlipped"],
            serde_json::json!(true)
        );
    }

    fn make_test_modifier(
        id: &str,
        card_id: &str,
        player_id: &PlayerId,
        scope: mk_types::modifier::ModifierScope,
        effect: mk_types::modifier::ModifierEffect,
    ) -> mk_types::modifier::ActiveModifier {
        mk_types::modifier::ActiveModifier {
            id: mk_types::ids::ModifierId::from(id),
            source: mk_types::modifier::ModifierSource::Card {
                card_id: CardId::from(card_id),
                player_id: player_id.clone(),
            },
            duration: mk_types::modifier::ModifierDuration::Combat,
            scope,
            effect,
            created_at_round: 1,
            created_by_player_id: player_id.clone(),
        }
    }

    fn enemy_stat_effect(
        stat: mk_types::modifier::EnemyStat,
        amount: i32,
        minimum: u32,
    ) -> mk_types::modifier::ModifierEffect {
        mk_types::modifier::ModifierEffect::EnemyStat {
            stat,
            amount,
            minimum,
            attack_index: None,
            per_resistance: false,
            fortified_amount: None,
            exclude_resistance: None,
        }
    }

    fn make_armor_modifier(
        id: &str,
        card_id: &str,
        player_id: &PlayerId,
        scope: mk_types::modifier::ModifierScope,
        amount: i32,
        minimum: u32,
    ) -> mk_types::modifier::ActiveModifier {
        let effect = enemy_stat_effect(mk_types::modifier::EnemyStat::Armor, amount, minimum);
        make_test_modifier(id, card_id, player_id, scope, effect)
    }

    #[test]
    fn combat_enemy_effective_armor_reduction_clamp_and_wire_serde() {
        use mk_data::cards::CARD_TREMOR;
        use mk_data::enemies::ENEMY_PROWLERS;
        use mk_data::enemy_piles::format_enemy_token_id;
        use mk_types::modifier::ModifierScope;

        let mut state = create_solo_game(42, Hero::Arythea);
        let player_id = state.players[0].id.clone();
        crate::combat::execute_enter_combat_entries(
            &mut state,
            0,
            &[crate::combat::CombatEnemyEntry::encounter_only(
                format_enemy_token_id(ENEMY_PROWLERS, 1).into(),
                true,
            )],
            false,
            None,
            crate::combat::EnterCombatOptions::default(),
        )
        .unwrap();

        // Unmodified Prowlers: base armor 3 == effective armor 3.
        let unmodified = to_client_state(&state, &player_id);
        let enemy = &unmodified.combat.as_ref().unwrap().enemies[0];
        assert_eq!(enemy.armor, 3);
        assert_eq!(enemy.effective_armor, 3);

        // Tremor (-3, minimum 1) clamps effective armor at 1 while preserving printed armor 3.
        state.active_modifiers.push(make_armor_modifier(
            "mod_tremor",
            CARD_TREMOR,
            &player_id,
            ModifierScope::AllEnemies,
            -3,
            1,
        ));

        let reduced = to_client_state(&state, &player_id);
        let enemy = &reduced.combat.as_ref().unwrap().enemies[0];
        assert_eq!(enemy.armor, 3);
        assert_eq!(enemy.effective_armor, 1);

        // Wire JSON emits camelCase `effectiveArmor`, and snapshots missing it still deserialize.
        let mut json: serde_json::Value = serde_json::to_value(enemy).unwrap();
        assert_eq!(json["armor"], 3);
        assert_eq!(json["effectiveArmor"], 1);
        json.as_object_mut().unwrap().remove("effectiveArmor");
        let legacy: ClientCombatEnemy =
            serde_json::from_value(json).expect("legacy snapshot without effectiveArmor should deserialize");
        assert_eq!(legacy.armor, 3);
        assert_eq!(legacy.effective_armor, 0);
    }

    #[test]
    fn combat_enemy_effective_armor_respects_arcane_immunity_and_city_bonuses() {
        use mk_data::cards::CARD_TREMOR;
        use mk_data::enemies::ENEMY_GRIM_LEGIONNARIES;
        use mk_data::enemy_piles::format_enemy_token_id;
        use mk_types::modifier::ModifierScope;

        let mut state = create_solo_game(42, Hero::Arythea);
        let player_id = state.players[0].id.clone();
        crate::combat::execute_enter_combat_entries(
            &mut state,
            0,
            &[crate::combat::CombatEnemyEntry::encounter_only(
                format_enemy_token_id(ENEMY_GRIM_LEGIONNARIES, 1).into(),
                true,
            )],
            true,
            None,
            crate::combat::EnterCombatOptions {
                city_color: Some(BasicManaColor::White),
                ..Default::default()
            },
        )
        .unwrap();

        state.active_modifiers.push(make_armor_modifier(
            "mod_tremor",
            CARD_TREMOR,
            &player_id,
            ModifierScope::AllEnemies,
            -3,
            1,
        ));

        // Grim Legionnaries (armor 10, ArcaneImmunity): White City +1 applies, Tremor is ignored.
        let client = to_client_state(&state, &player_id);
        let enemy = &client.combat.as_ref().unwrap().enemies[0];
        assert_eq!(enemy.armor, 10);
        assert_eq!(enemy.effective_armor, 11);

        // Without White City, ArcaneImmunity still ignores Tremor -> effective_armor == armor.
        state.combat.as_mut().unwrap().city_color = None;
        let client = to_client_state(&state, &player_id);
        let enemy = &client.combat.as_ref().unwrap().enemies[0];
        assert_eq!(enemy.armor, 10);
        assert_eq!(enemy.effective_armor, 10);
    }

    #[test]
    fn combat_enemy_effective_armor_tracks_elusive_phase_block_and_nullifier() {
        use mk_data::enemies::ENEMY_ORC_TRACKER;
        use mk_data::enemy_piles::format_enemy_token_id;
        use mk_data::skills::SKILL_WOLFHAWK_KNOW_YOUR_PREY;
        use mk_types::modifier::{
            ActiveModifier, ModifierDuration, ModifierEffect, ModifierScope, ModifierSource,
        };

        let mut state = create_solo_game(42, Hero::Arythea);
        let player_id = state.players[0].id.clone();
        crate::combat::execute_enter_combat_entries(
            &mut state,
            0,
            &[crate::combat::CombatEnemyEntry::encounter_only(
                format_enemy_token_id(ENEMY_ORC_TRACKER, 1).into(),
                true,
            )],
            false,
            None,
            crate::combat::EnterCombatOptions::default(),
        )
        .unwrap();

        // Orc Tracker: printed armor 3, elusive armor 6 across RangedSiege, Block, AssignDamage, unblocked Attack.
        for phase in [
            CombatPhase::RangedSiege,
            CombatPhase::Block,
            CombatPhase::AssignDamage,
            CombatPhase::Attack,
        ] {
            state.combat.as_mut().unwrap().phase = phase;
            let client = to_client_state(&state, &player_id);
            let enemy = &client.combat.as_ref().unwrap().enemies[0];
            assert_eq!(enemy.armor, 3);
            assert_eq!(
                enemy.effective_armor, 6,
                "unblocked Orc Tracker should show elusive armor 6 in {phase:?}"
            );
        }

        // Blocked in Attack phase drops effective armor back to base 3.
        state.combat.as_mut().unwrap().enemies[0].is_blocked = true;
        let client = to_client_state(&state, &player_id);
        let enemy = &client.combat.as_ref().unwrap().enemies[0];
        assert_eq!(enemy.armor, 3);
        assert_eq!(enemy.effective_armor, 3);

        // Unblocked in RangedSiege with Know Your Prey nullifying Elusive also shows base 3.
        let combat = state.combat.as_mut().unwrap();
        combat.phase = CombatPhase::RangedSiege;
        combat.enemies[0].is_blocked = false;
        let enemy_instance_id = combat.enemies[0].instance_id.as_str().to_string();
        state.active_modifiers.push(ActiveModifier {
            id: mk_types::ids::ModifierId::from("mod_nullify_elusive"),
            source: ModifierSource::Skill {
                skill_id: SkillId::from(SKILL_WOLFHAWK_KNOW_YOUR_PREY),
                player_id: player_id.clone(),
            },
            duration: ModifierDuration::Combat,
            scope: ModifierScope::OneEnemy {
                enemy_id: enemy_instance_id,
            },
            effect: ModifierEffect::AbilityNullifier {
                ability: Some(EnemyAbilityType::Elusive),
                ignore_arcane_immunity: false,
            },
            created_at_round: 1,
            created_by_player_id: player_id.clone(),
        });
        let client = to_client_state(&state, &player_id);
        let enemy = &client.combat.as_ref().unwrap().enemies[0];
        assert_eq!(enemy.armor, 3);
        assert_eq!(enemy.effective_armor, 3);
    }

    #[test]
    fn combat_enemy_effective_armor_handles_increases_and_net_zero_cancellation() {
        use mk_data::cards::CARD_CHILL;
        use mk_data::enemies::ENEMY_PROWLERS;
        use mk_data::enemy_piles::format_enemy_token_id;
        use mk_types::modifier::ModifierScope;

        let mut state = create_solo_game(42, Hero::Arythea);
        let player_id = state.players[0].id.clone();
        crate::combat::execute_enter_combat_entries(
            &mut state,
            0,
            &[crate::combat::CombatEnemyEntry::encounter_only(
                format_enemy_token_id(ENEMY_PROWLERS, 1).into(),
                true,
            )],
            true,
            None,
            crate::combat::EnterCombatOptions {
                city_color: Some(BasicManaColor::White),
                ..Default::default()
            },
        )
        .unwrap();

        let enemy_instance_id = state.combat.as_ref().unwrap().enemies[0]
            .instance_id
            .as_str()
            .to_string();

        // White City (+1) + Defend (+2) + Vampiric (+1) => 3 + 4 = 7.
        {
            let combat = state.combat.as_mut().unwrap();
            combat.defend_bonuses.insert(enemy_instance_id.clone(), 2);
            combat.vampiric_armor_bonus.insert(enemy_instance_id.clone(), 1);
        }
        let increased = to_client_state(&state, &player_id);
        let enemy = &increased.combat.as_ref().unwrap().enemies[0];
        assert_eq!(enemy.armor, 3);
        assert_eq!(enemy.effective_armor, 7);

        // Net-zero cancellation: White City (+1) + -1 armor modifier => effective_armor == armor (3).
        {
            let combat = state.combat.as_mut().unwrap();
            combat.defend_bonuses.clear();
            combat.vampiric_armor_bonus.clear();
        }
        state.active_modifiers.push(make_armor_modifier(
            "mod_minus_one",
            CARD_CHILL,
            &player_id,
            ModifierScope::OneEnemy {
                enemy_id: enemy_instance_id,
            },
            -1,
            1,
        ));
        let cancelled = to_client_state(&state, &player_id);
        let enemy = &cancelled.combat.as_ref().unwrap().enemies[0];
        assert_eq!(enemy.armor, 3);
        assert_eq!(enemy.effective_armor, 3);
    }

    #[test]
    fn combat_enemy_effective_armor_preserves_owner_modifiers_during_coop_assign_damage() {
        use std::collections::BTreeMap;
        use mk_data::cards::CARD_TREMOR;
        use mk_data::enemies::{ENEMY_PROWLERS, ENEMY_WOLF_RIDERS};
        use mk_data::enemy_piles::format_enemy_token_id;
        use mk_types::modifier::ModifierScope;

        const ENEMY_0: &str = "enemy_0";
        const ENEMY_1: &str = "enemy_1";

        let mut state = create_two_player_game(42, Hero::Arythea, Hero::Tovak);
        let p0 = state.players[0].id.clone();
        let p1 = state.players[1].id.clone();

        let mut assignments = BTreeMap::new();
        assignments.insert(p0.as_str().to_string(), vec![ENEMY_0.to_string()]);
        assignments.insert(p1.as_str().to_string(), vec![ENEMY_1.to_string()]);

        crate::combat::execute_enter_combat_entries(
            &mut state,
            0,
            &[
                crate::combat::CombatEnemyEntry::encounter_only(
                    format_enemy_token_id(ENEMY_PROWLERS, 1).into(),
                    true,
                ),
                crate::combat::CombatEnemyEntry::encounter_only(
                    format_enemy_token_id(ENEMY_WOLF_RIDERS, 1).into(),
                    true,
                ),
            ],
            true,
            None,
            crate::combat::EnterCombatOptions {
                enemy_assignments: Some(assignments),
                ..Default::default()
            },
        )
        .unwrap();

        // Player 0 casts Tremor (AllEnemies, -2): applies only to p0's assigned enemy (enemy_0).
        state.active_modifiers.push(make_armor_modifier(
            "mod_p0_tremor",
            CARD_TREMOR,
            &p0,
            ModifierScope::AllEnemies,
            -2,
            1,
        ));

        // Advance to AssignDamage with Player 1 as active sequential cooperative fighter.
        {
            let combat = state.combat.as_mut().unwrap();
            combat.phase = CombatPhase::AssignDamage;
            combat.enemies[0].is_blocked = true;
            combat.cooperative_participants = vec![p0.clone(), p1.clone()];
            combat.active_cooperative_participant_idx = Some(1);
        }

        // Verify current_player_id really rotated to Player 1 (proves the guard isn't masked).
        let view_p1 = to_client_state(&state, &p1);
        assert_eq!(view_p1.current_player_id, p1);
        let enemies_p1 = &view_p1.combat.as_ref().unwrap().enemies;
        assert_eq!(enemies_p1[0].armor, 3);
        assert_eq!(enemies_p1[0].effective_armor, 1);
        assert_eq!(enemies_p1[1].armor, 4);
        assert_eq!(enemies_p1[1].effective_armor, 4);

        // Player 0's view also sees the exact same per-owner effective armor.
        let view_p0 = to_client_state(&state, &p0);
        let enemies_p0 = &view_p0.combat.as_ref().unwrap().enemies;
        assert_eq!(enemies_p0[0].effective_armor, 1);
        assert_eq!(enemies_p0[1].effective_armor, 4);
    }

    // -------------------------------------------------------------------------
    // attacks_damage_remaining (#1401)
    // -------------------------------------------------------------------------

    const UNIT_0: &str = "unit_0";
    const UNIT_1: &str = "unit_1";

    fn enter_single_enemy_combat(
        state: &mut GameState,
        enemy_id: &str,
        options: crate::combat::EnterCombatOptions,
    ) {
        use mk_data::enemy_piles::format_enemy_token_id;
        crate::combat::execute_enter_combat_entries(
            state,
            0,
            &[crate::combat::CombatEnemyEntry::encounter_only(
                format_enemy_token_id(enemy_id, 1).into(),
                true,
            )],
            false,
            None,
            options,
        )
        .unwrap();
    }

    fn push_test_unit(state: &mut GameState, instance_id: &str, unit_id: &str) {
        let level = mk_data::units::get_unit(unit_id).unwrap().level;
        state.players[0].units.push(crate::make_unit(instance_id, unit_id, level, false));
    }

    fn attacks_damage(state: &GameState, viewer: &PlayerId) -> Vec<Vec<ClientEnemyAttackDamage>> {
        to_client_state(state, viewer)
            .combat
            .expect("combat")
            .enemies
            .into_iter()
            .map(|enemy| enemy.attacks_damage_remaining)
            .collect()
    }

    fn physical(total_damage: u32, remaining_damage: u32) -> ClientEnemyAttackDamage {
        ClientEnemyAttackDamage {
            total_damage,
            remaining_damage,
            element: Element::Physical,
            is_brutal: false,
            is_poison: false,
            is_paralyze: false,
        }
    }

    /// Every offered `AssignDamageTo*` must point at an attack the wire reports as having the
    /// exact remaining damage the engine will resolve (> 0).
    fn assert_offered_assignments_match_wire(
        state: &GameState,
        undo: &crate::undo::UndoStack,
        viewer: &PlayerId,
    ) {
        use mk_types::legal_action::LegalAction;
        let combat = state.combat.as_ref().unwrap();
        let player = &state.players[0];
        let damage = attacks_damage(state, viewer);
        let legal = crate::legal_actions::enumerate_legal_actions_with_undo(state, 0, undo);
        for action in &legal.actions {
            let (LegalAction::AssignDamageToHero { enemy_index, attack_index }
            | LegalAction::AssignDamageToUnit { enemy_index, attack_index, .. }) = action
            else {
                continue;
            };
            let enemy = &combat.enemies[*enemy_index];
            let def = mk_data::enemies::get_enemy(enemy.enemy_id.as_str()).unwrap();
            let engine_remaining = crate::combat_resolution::effective_enemy_attack(
                combat,
                enemy,
                def,
                *attack_index,
                &state.active_modifiers,
                &player.id,
            )
            .remaining_damage();
            let wire_remaining = damage[*enemy_index][*attack_index].remaining_damage;
            assert!(wire_remaining > 0, "{action:?} offered while wire reports 0 remaining");
            assert_eq!(wire_remaining, engine_remaining, "{action:?} wire/engine mismatch");
        }
    }

    #[test]
    fn attacks_damage_remaining_tracks_split_unit_assignment_and_undo() {
        use mk_data::enemies::ENEMY_IRONCLADS;
        use mk_data::units::{UNIT_PEASANTS, UNIT_UTEM_GUARDSMEN};
        use mk_types::ids::UnitInstanceId;
        use mk_types::legal_action::LegalAction;

        let mut state = create_solo_game(42, Hero::Arythea);
        state.round_phase = RoundPhase::PlayerTurns;
        let player_id = state.players[0].id.clone();
        enter_single_enemy_combat(&mut state, ENEMY_IRONCLADS, Default::default());
        state.combat.as_mut().unwrap().phase = CombatPhase::AssignDamage;
        push_test_unit(&mut state, UNIT_0, UNIT_PEASANTS);
        push_test_unit(&mut state, UNIT_1, UNIT_UTEM_GUARDSMEN);

        let brutal = |remaining_damage| ClientEnemyAttackDamage {
            is_brutal: true,
            ..physical(8, remaining_damage)
        };
        let mut undo = crate::undo::UndoStack::new();
        let apply = |state: &mut GameState, undo: &mut crate::undo::UndoStack, action: LegalAction| {
            let legal = crate::legal_actions::enumerate_legal_actions_with_undo(state, 0, undo);
            assert!(legal.actions.contains(&action), "{action:?} must be legal");
            crate::action_pipeline::apply_legal_action(state, undo, 0, &action, legal.epoch).unwrap();
        };
        let assign = |unit: &str| LegalAction::AssignDamageToUnit {
            enemy_index: 0,
            attack_index: 0,
            unit_instance_id: UnitInstanceId::from(unit),
        };

        // Ironclads: 4 Physical Brutal => 8 incoming, all of it unassigned.
        assert_eq!(attacks_damage(&state, &player_id), vec![vec![brutal(8)]]);
        assert_offered_assignments_match_wire(&state, &undo, &player_id);

        // Peasants (Armor 3) absorb 3 => 5 carryover on the same attack.
        apply(&mut state, &mut undo, assign(UNIT_0));
        assert_eq!(attacks_damage(&state, &player_id), vec![vec![brutal(5)]]);
        assert_offered_assignments_match_wire(&state, &undo, &player_id);

        // Undo restores the full 8.
        apply(&mut state, &mut undo, LegalAction::Undo);
        assert_eq!(attacks_damage(&state, &player_id), vec![vec![brutal(8)]]);

        // Peasants (3) + Utem Guardsmen (5) absorb all 8 => nothing left to assign.
        apply(&mut state, &mut undo, assign(UNIT_0));
        apply(&mut state, &mut undo, assign(UNIT_1));
        assert_eq!(attacks_damage(&state, &player_id), vec![vec![brutal(0)]]);
        let legal = crate::legal_actions::enumerate_legal_actions_with_undo(&state, 0, &undo);
        assert!(!legal.actions.iter().any(|action| matches!(
            action,
            LegalAction::AssignDamageToHero { .. } | LegalAction::AssignDamageToUnit { .. }
        )));
    }

    #[test]
    fn attacks_damage_remaining_applies_modifiers_city_bonuses_and_element_conversion() {
        use mk_data::enemies::{ENEMY_FIRE_MAGES, ENEMY_IRONCLADS, ENEMY_ORC_SKIRMISHERS, ENEMY_PROWLERS};
        use mk_types::modifier::{ModifierEffect, ModifierScope};

        let damage_for = |enemy_id: &str,
                          city_color: Option<BasicManaColor>,
                          tweak: &dyn Fn(&mut GameState, &PlayerId)|
         -> Vec<ClientEnemyAttackDamage> {
            let mut state = create_solo_game(42, Hero::Arythea);
            let player_id = state.players[0].id.clone();
            enter_single_enemy_combat(
                &mut state,
                enemy_id,
                crate::combat::EnterCombatOptions {
                    city_color,
                    ..Default::default()
                },
            );
            state.combat.as_mut().unwrap().phase = CombatPhase::AssignDamage;
            tweak(&mut state, &player_id);
            attacks_damage(&state, &player_id).remove(0)
        };
        let no_tweak = |_: &mut GameState, _: &PlayerId| {};

        // Prowlers: 4 Physical baseline.
        assert_eq!(damage_for(ENEMY_PROWLERS, None, &no_tweak), vec![physical(4, 4)]);

        // EnemyAttack -1 modifier plus a 1-point Cumbersome reduction => 2.
        let reduced = damage_for(ENEMY_PROWLERS, None, &|state, player_id| {
            state.active_modifiers.push(make_test_modifier(
                "mod_attack_minus_one",
                mk_data::cards::CARD_TREMOR,
                player_id,
                ModifierScope::AllEnemies,
                enemy_stat_effect(mk_types::modifier::EnemyStat::Attack, -1, 0),
            ));
            let combat = state.combat.as_mut().unwrap();
            let id = combat.enemies[0].instance_id.as_str().to_string();
            combat
                .cumbersome_attack_reductions
                .entry(id)
                .or_default()
                .insert(0, 1);
        });
        assert_eq!(reduced, vec![physical(2, 2)]);

        // Red City grants Brutal to Physical attacks; Green City grants Poison.
        let red = damage_for(ENEMY_PROWLERS, Some(BasicManaColor::Red), &no_tweak);
        assert_eq!(red, vec![ClientEnemyAttackDamage { is_brutal: true, ..physical(8, 8) }]);
        let green = damage_for(ENEMY_PROWLERS, Some(BasicManaColor::Green), &no_tweak);
        assert_eq!(green, vec![ClientEnemyAttackDamage { is_poison: true, ..physical(4, 4) }]);

        // Blue City adds +2 to Fire attacks: Fire Mages 6 => 8 Fire.
        let blue = damage_for(ENEMY_FIRE_MAGES, Some(BasicManaColor::Blue), &no_tweak);
        assert_eq!(
            blue,
            vec![ClientEnemyAttackDamage { element: Element::Fire, ..physical(8, 8) }]
        );

        // ConvertAttackElement Fire -> Physical changes the reported element, not the damage.
        let converted = damage_for(ENEMY_FIRE_MAGES, None, &|state, player_id| {
            state.active_modifiers.push(make_test_modifier(
                "mod_convert_fire",
                mk_data::cards::CARD_TREMOR,
                player_id,
                ModifierScope::AllEnemies,
                ModifierEffect::ConvertAttackElement {
                    from_element: Element::Fire,
                    to_element: Element::Physical,
                    attack_index: None,
                },
            ));
        });
        assert_eq!(converted, vec![physical(6, 6)]);

        // A Brutal nullifier drops Ironclads back to 4 and clears the Brutal flag.
        let nullified = damage_for(ENEMY_IRONCLADS, None, &|state, player_id| {
            state.active_modifiers.push(make_test_modifier(
                "mod_nullify_brutal",
                mk_data::cards::CARD_TREMOR,
                player_id,
                ModifierScope::AllEnemies,
                ModifierEffect::AbilityNullifier {
                    ability: Some(EnemyAbilityType::Brutal),
                    ignore_arcane_immunity: false,
                },
            ));
        });
        assert_eq!(nullified, vec![physical(4, 4)]);

        // Multi-attack: a blocked attack reports 0 remaining while its sibling keeps its damage.
        let partially_blocked = damage_for(ENEMY_ORC_SKIRMISHERS, None, &|state, _| {
            state.combat.as_mut().unwrap().enemies[0].attacks_blocked[0] = true;
        });
        assert_eq!(partially_blocked, vec![physical(1, 0), physical(1, 1)]);

        // An enemy that can no longer attack (defeated) keeps its total but has nothing left to assign.
        let defeated = damage_for(ENEMY_PROWLERS, None, &|state, _| {
            state.combat.as_mut().unwrap().enemies[0].is_defeated = true;
        });
        assert_eq!(defeated, vec![physical(4, 0)]);
    }

    #[test]
    fn attacks_damage_remaining_preserves_owner_modifiers_during_coop_assign_damage() {
        use std::collections::BTreeMap;
        use mk_data::enemies::{ENEMY_PROWLERS, ENEMY_WOLF_RIDERS};
        use mk_data::enemy_piles::format_enemy_token_id;
        use mk_types::modifier::ModifierScope;

        const ENEMY_0: &str = "enemy_0";
        const ENEMY_1: &str = "enemy_1";

        let mut state = create_two_player_game(42, Hero::Arythea, Hero::Tovak);
        let p0 = state.players[0].id.clone();
        let p1 = state.players[1].id.clone();

        let mut assignments = BTreeMap::new();
        assignments.insert(p0.as_str().to_string(), vec![ENEMY_0.to_string()]);
        assignments.insert(p1.as_str().to_string(), vec![ENEMY_1.to_string()]);

        crate::combat::execute_enter_combat_entries(
            &mut state,
            0,
            &[
                crate::combat::CombatEnemyEntry::encounter_only(
                    format_enemy_token_id(ENEMY_PROWLERS, 1).into(),
                    true,
                ),
                crate::combat::CombatEnemyEntry::encounter_only(
                    format_enemy_token_id(ENEMY_WOLF_RIDERS, 1).into(),
                    true,
                ),
            ],
            true,
            None,
            crate::combat::EnterCombatOptions {
                enemy_assignments: Some(assignments),
                ..Default::default()
            },
        )
        .unwrap();

        // Player 0's AllEnemies -2 attack modifier applies only to Player 0's enemy (Prowlers).
        state.active_modifiers.push(make_test_modifier(
            "mod_p0_attack_minus_two",
            mk_data::cards::CARD_TREMOR,
            &p0,
            ModifierScope::AllEnemies,
            enemy_stat_effect(mk_types::modifier::EnemyStat::Attack, -2, 0),
        ));

        // enemy_0 blocked so the cooperative damage assignee rotates to Player 1.
        {
            let combat = state.combat.as_mut().unwrap();
            combat.phase = CombatPhase::AssignDamage;
            combat.enemies[0].is_blocked = true;
            combat.enemies[0].attacks_blocked[0] = true;
        }

        let view_p1 = to_client_state(&state, &p1);
        assert_eq!(view_p1.current_player_id, p1);
        let expected = vec![vec![physical(2, 0)], vec![physical(3, 3)]];
        assert_eq!(attacks_damage(&state, &p1), expected);
        assert_eq!(attacks_damage(&state, &p0), expected);
    }

    #[test]
    fn attacks_damage_remaining_omitted_outside_assign_damage_and_legacy_serde() {
        use mk_data::enemies::ENEMY_IRONCLADS;

        let mut state = create_solo_game(42, Hero::Arythea);
        let player_id = state.players[0].id.clone();
        enter_single_enemy_combat(&mut state, ENEMY_IRONCLADS, Default::default());

        let enemy_json = |state: &GameState| {
            let client = to_client_state(state, &player_id);
            serde_json::to_value(&client.combat.unwrap().enemies[0]).unwrap()
        };

        for phase in [CombatPhase::RangedSiege, CombatPhase::Block, CombatPhase::Attack] {
            state.combat.as_mut().unwrap().phase = phase;
            let json = enemy_json(&state);
            assert!(
                json.get("attacksDamageRemaining").is_none(),
                "attacksDamageRemaining must be omitted in {phase:?}"
            );
        }

        state.combat.as_mut().unwrap().phase = CombatPhase::AssignDamage;
        let mut json = enemy_json(&state);
        assert_eq!(
            json["attacksDamageRemaining"],
            serde_json::json!([{
                "totalDamage": 8,
                "remainingDamage": 8,
                "element": "physical",
                "isBrutal": true,
                "isPoison": false,
                "isParalyze": false,
            }])
        );

        // Legacy snapshots without the field still deserialize, with an empty list.
        json.as_object_mut().unwrap().remove("attacksDamageRemaining");
        let legacy: ClientCombatEnemy = serde_json::from_value(json)
            .expect("legacy snapshot without attacksDamageRemaining should deserialize");
        assert!(legacy.attacks_damage_remaining.is_empty());
    }

    #[test]
    fn pending_damage_enemy_id_advances_between_two_unblocked_summons() {
        use mk_data::enemies::{ENEMY_ORC_SUMMONERS, ENEMY_PROWLERS, ENEMY_WOLF_RIDERS};
        use mk_data::enemy_piles::format_enemy_token_id;
        use mk_types::ids::{CombatInstanceId, EnemyId};
        use mk_types::legal_action::LegalAction;

        const SUMMON_A: &str = "summon_0";
        const SUMMON_B: &str = "summon_1";

        let mut state = create_solo_game(42, Hero::Arythea);
        state.round_phase = RoundPhase::PlayerTurns;
        let player_id = state.players[0].id.clone();

        crate::combat::execute_enter_combat_entries(
            &mut state,
            0,
            &[crate::combat::CombatEnemyEntry::encounter_only(
                format_enemy_token_id(ENEMY_ORC_SUMMONERS, 1).into(),
                true,
            )],
            false,
            None,
            crate::combat::EnterCombatOptions::default(),
        )
        .unwrap();

        {
            let combat = state.combat.as_mut().unwrap();
            combat.phase = CombatPhase::AssignDamage;
            combat.enemies[0].is_summoner_hidden = true;
            let summoner_id = combat.enemies[0].instance_id.clone();
            combat.enemies.push(CombatEnemy {
                instance_id: CombatInstanceId::from(SUMMON_A),
                enemy_id: EnemyId::from(ENEMY_PROWLERS),
                is_blocked: false,
                is_defeated: false,
                damage_assigned: false,
                is_required_for_conquest: false,
                summoned_by_instance_id: Some(summoner_id.clone()),
                is_summoner_hidden: false,
                attacks_blocked: vec![false],
                attacks_damage_assigned: vec![false],
                attacks_cancelled: vec![false],
                origin: CombatEnemyOrigin::default(),
            });
            combat.enemies.push(CombatEnemy {
                instance_id: CombatInstanceId::from(SUMMON_B),
                enemy_id: EnemyId::from(ENEMY_WOLF_RIDERS),
                is_blocked: false,
                is_defeated: false,
                damage_assigned: false,
                is_required_for_conquest: false,
                summoned_by_instance_id: Some(summoner_id),
                is_summoner_hidden: false,
                attacks_blocked: vec![false],
                attacks_damage_assigned: vec![false],
                attacks_cancelled: vec![false],
                origin: CombatEnemyOrigin::default(),
            });
        }

        let before_first = to_client_state(&state, &player_id);
        assert_eq!(
            before_first.combat.as_ref().unwrap().pending_damage_enemy_id,
            Some(CombatInstanceId::from(SUMMON_A)),
        );

        let mut undo = crate::undo::UndoStack::new();
        let legal = crate::legal_actions::enumerate_legal_actions_with_undo(&state, 0, &undo);
        let assign_first = legal
            .actions
            .iter()
            .find(|a| matches!(a, LegalAction::AssignDamageToHero { .. }))
            .cloned()
            .expect("expected hero damage assignment for first summon");
        crate::action_pipeline::apply_legal_action(&mut state, &mut undo, 0, &assign_first, legal.epoch)
            .unwrap();

        let after_first = to_client_state(&state, &player_id);
        assert_eq!(
            after_first.combat.as_ref().unwrap().pending_damage_enemy_id,
            Some(CombatInstanceId::from(SUMMON_B)),
        );
    }

    #[test]
    fn eligible_attack_targets_and_effective_resistances_reflect_expose_modifiers() {
        use mk_data::cards::CARD_EXPOSE;
        use mk_data::enemies::{ENEMY_DIGGERS, ENEMY_IRONCLADS, ENEMY_PROWLERS};
        use mk_data::enemy_piles::format_enemy_token_id;
        use mk_types::ids::{CombatInstanceId, ModifierId};
        use mk_types::legal_action::LegalAction;
        use mk_types::modifier::{
            ActiveModifier, ModifierDuration, ModifierEffect, ModifierScope, ModifierSource,
        };

        const ENEMY_0: &str = "enemy_0";
        const ENEMY_1: &str = "enemy_1";
        const ENEMY_2: &str = "enemy_2";

        let mut state = create_solo_game(42, Hero::Arythea);
        state.round_phase = RoundPhase::PlayerTurns;
        let player_id = state.players[0].id.clone();

        // Fortified site: Diggers (Fortified) starts doubly fortified, Prowlers & Ironclads singly fortified.
        crate::combat::execute_enter_combat_entries(
            &mut state,
            0,
            &[
                crate::combat::CombatEnemyEntry::encounter_only(
                    format_enemy_token_id(ENEMY_DIGGERS, 1).into(),
                    true,
                ),
                crate::combat::CombatEnemyEntry::encounter_only(
                    format_enemy_token_id(ENEMY_PROWLERS, 1).into(),
                    true,
                ),
                crate::combat::CombatEnemyEntry::encounter_only(
                    format_enemy_token_id(ENEMY_IRONCLADS, 1).into(),
                    true,
                ),
            ],
            true,
            None,
            crate::combat::EnterCombatOptions::default(),
        )
        .unwrap();

        // Expose removes enemy_0's Fortified ability and removes enemy_2's Physical resistance.
        state.active_modifiers.push(ActiveModifier {
            id: ModifierId::from("mod_expose_fort"),
            source: ModifierSource::Card {
                card_id: CardId::from(CARD_EXPOSE),
                player_id: player_id.clone(),
            },
            duration: ModifierDuration::Combat,
            scope: ModifierScope::OneEnemy {
                enemy_id: ENEMY_0.to_string(),
            },
            effect: ModifierEffect::AbilityNullifier {
                ability: Some(EnemyAbilityType::Fortified),
                ignore_arcane_immunity: false,
            },
            created_at_round: state.round,
            created_by_player_id: player_id.clone(),
        });
        state.active_modifiers.push(ActiveModifier {
            id: ModifierId::from("mod_expose_res"),
            source: ModifierSource::Card {
                card_id: CardId::from(CARD_EXPOSE),
                player_id: player_id.clone(),
            },
            duration: ModifierDuration::Combat,
            scope: ModifierScope::OneEnemy {
                enemy_id: ENEMY_2.to_string(),
            },
            effect: ModifierEffect::RemoveResistances,
            created_at_round: state.round,
            created_by_player_id: player_id.clone(),
        });

        let view = to_client_state(&state, &player_id);
        let combat_view = view.combat.as_ref().unwrap();
        assert_eq!(
            combat_view.eligible_attack_targets,
            Some(vec![
                CombatInstanceId::from(ENEMY_0),
                CombatInstanceId::from(ENEMY_1),
                CombatInstanceId::from(ENEMY_2),
            ]),
        );
        // Ironclads retains printed Physical resistance while effective_resistances is empty.
        assert_eq!(combat_view.enemies[2].resistances, vec![ResistanceElement::Physical]);
        assert_eq!(combat_view.enemies[2].effective_resistances, Some(vec![]));

        // Selecting index 1 (enemy_1) and confirming must declare enemy_1, not enemy_0.
        let mut undo = crate::undo::UndoStack::new();
        let legal = crate::legal_actions::enumerate_legal_actions_with_undo(&state, 0, &undo);
        crate::action_pipeline::apply_legal_action(
            &mut state,
            &mut undo,
            0,
            &LegalAction::SubsetSelect { index: 1 },
            legal.epoch,
        )
        .unwrap();
        let legal_confirm = crate::legal_actions::enumerate_legal_actions_with_undo(&state, 0, &undo);
        crate::action_pipeline::apply_legal_action(
            &mut state,
            &mut undo,
            0,
            &LegalAction::SubsetConfirm,
            legal_confirm.epoch,
        )
        .unwrap();
        assert_eq!(
            state.combat.as_ref().unwrap().declared_attack_targets,
            Some(vec![CombatInstanceId::from(ENEMY_1)]),
        );
    }

    #[test]
    fn client_attack_leaves_out_what_earlier_attacks_spent() {
        let mut state = create_solo_game(42, Hero::Arythea);
        let player_id = state.players[0].id.clone();
        let accumulator = &mut state.players[0].combat_accumulator;
        accumulator.attack.normal = 7;
        accumulator.attack.normal_elements = ElementalValues {
            physical: 5,
            fire: 2,
            ..Default::default()
        };
        accumulator.attack.siege = 3;
        accumulator.attack.siege_elements.ice = 3;
        accumulator.assigned_attack.normal_elements.physical = 4;
        accumulator.assigned_attack.siege_elements.ice = 3;

        let attack = to_client_state(&state, &player_id).players[0]
            .combat_accumulator
            .attack;

        assert_eq!(attack.normal, 3);
        assert_eq!(attack.normal_elements.physical, 1);
        assert_eq!(attack.normal_elements.fire, 2);
        assert_eq!(attack.siege, 0);
        assert_eq!(attack.siege_elements.ice, 0);
        assert_eq!(attack.ranged, 0);
    }

    #[test]
    fn stolen_mana_die_marks_is_used_after_spending() {
        use mk_types::ids::SourceDieId;

        const DIE_ID: &str = "die_stolen_red";
        let mut state = create_solo_game(42, Hero::Arythea);
        state.round_phase = RoundPhase::PlayerTurns;
        let player_id = state.players[0].id.clone();

        state.source.dice.push(SourceDie {
            id: SourceDieId::from(DIE_ID),
            color: ManaColor::Red,
            is_depleted: false,
            taken_by_player_id: Some(player_id.clone()),
        });
        state.players[0].tactic_state.stored_mana_die = Some(StoredManaDie {
            die_id: SourceDieId::from(DIE_ID),
            color: ManaColor::Red,
        });

        let before = to_client_state(&state, &player_id);
        let die_before = before.players[0].stolen_mana_die.as_ref().unwrap();
        assert_eq!(die_before.is_used, None);

        assert!(crate::mana::spend_source_die(&mut state, 0, DIE_ID));
        let after = to_client_state(&state, &player_id);
        let die_after = after.players[0].stolen_mana_die.as_ref().unwrap();
        assert_eq!(die_after.is_used, Some(true));
    }

    #[test]
    fn client_tile_placement_redacts_rotation_when_unrevealed() {
        let mut state = create_solo_game(42, Hero::Arythea);
        let player_id = state.players[0].id.clone();

        state.map.tiles.push(mk_types::state::TilePlacement {
            tile_id: TileId::Countryside1,
            center_coord: mk_types::hex::HexCoord::new(1, -3),
            revealed: false,
            rotation: 4,
            revealed_by: None,
        });
        state.map.tiles.push(mk_types::state::TilePlacement {
            tile_id: TileId::Countryside2,
            center_coord: mk_types::hex::HexCoord::new(3, -2),
            revealed: true,
            rotation: 4,
            revealed_by: None,
        });

        let client = to_client_state(&state, &player_id);
        let hidden = &client.map.tiles[1];
        assert!(!hidden.revealed);
        assert_eq!(hidden.tile_id, None);
        assert_eq!(hidden.rotation, 0);

        let visible = &client.map.tiles[2];
        assert!(visible.revealed);
        assert_eq!(visible.tile_id, Some(TileId::Countryside2));
        assert_eq!(visible.rotation, 4);
    }

    #[test]
    fn client_state_projects_day_night_sequence_and_round_schedule() {
        let standard = create_solo_game(42, Hero::Arythea);
        let player_id = standard.players[0].id.clone();
        let standard_client = to_client_state(&standard, &player_id);
        assert_eq!(standard_client.day_night_sequence, None);
        assert_eq!(
            standard_client.round_schedule,
            Some(vec![
                TimeOfDay::Day,
                TimeOfDay::Night,
                TimeOfDay::Day,
                TimeOfDay::Night,
            ])
        );
        let standard_json = serde_json::to_value(&standard_client).unwrap();
        assert!(
            standard_json.get("dayNightSequence").is_none(),
            "Standard sequence must be omitted from ClientGameState JSON"
        );
        assert_eq!(
            standard_json["roundSchedule"],
            serde_json::json!(["day", "night", "day", "night"])
        );

        let mut all_night_cfg = mk_data::scenarios::solo_conquest();
        all_night_cfg.day_night_sequence = DayNightSequence::AllNight;
        let all_night = crate::setup::create_solo_game_with_scenario(
            42,
            Hero::Arythea,
            all_night_cfg,
            mk_data::scenarios::SCENARIO_SOLO_CONQUEST,
        );
        let all_night_client = to_client_state(&all_night, &player_id);
        assert_eq!(all_night_client.day_night_sequence, Some(DayNightSequence::AllNight));
        assert_eq!(all_night_client.round_schedule, Some(vec![TimeOfDay::Night; 6]));

        for reroll_initial_mana in [true, false] {
            let night_arrival_seq = DayNightSequence::NightArrival {
                reroll_initial_mana,
            };
            let mut na_cfg = mk_data::scenarios::solo_conquest();
            na_cfg.day_night_sequence = night_arrival_seq.clone();
            let na_game = crate::setup::create_solo_game_with_scenario(
                42,
                Hero::Arythea,
                na_cfg,
                mk_data::scenarios::SCENARIO_SOLO_CONQUEST,
            );
            let na_client = to_client_state(&na_game, &player_id);
            assert_eq!(na_client.day_night_sequence, Some(night_arrival_seq));
            assert_eq!(
                na_client.round_schedule,
                Some(vec![
                    TimeOfDay::Night,
                    TimeOfDay::Day,
                    TimeOfDay::Night,
                    TimeOfDay::Day,
                    TimeOfDay::Night,
                    TimeOfDay::Day,
                ])
            );
            let na_json = serde_json::to_value(&na_client).unwrap();
            assert_eq!(
                na_json["dayNightSequence"],
                serde_json::json!({
                    "mode": "night_arrival",
                    "rerollInitialMana": reroll_initial_mana
                })
            );
            assert_eq!(
                na_json["roundSchedule"],
                serde_json::json!(["night", "day", "night", "day", "night", "day"])
            );
        }

        let custom_seq = DayNightSequence::Custom {
            pattern: vec![TimeOfDay::Day, TimeOfDay::Day, TimeOfDay::Night],
        };
        let mut cfg = mk_data::scenarios::solo_conquest();
        cfg.day_night_sequence = custom_seq.clone();
        let custom = crate::setup::create_solo_game_with_scenario(
            42,
            Hero::Arythea,
            cfg,
            mk_data::scenarios::SCENARIO_SOLO_CONQUEST,
        );
        let custom_client = to_client_state(&custom, &player_id);
        assert_eq!(custom_client.day_night_sequence, Some(custom_seq));
        assert_eq!(
            custom_client.round_schedule,
            Some(vec![
                TimeOfDay::Day,
                TimeOfDay::Day,
                TimeOfDay::Night,
                TimeOfDay::Day,
                TimeOfDay::Day,
                TimeOfDay::Night,
            ])
        );
        let custom_json = serde_json::to_value(&custom_client).unwrap();
        assert_eq!(
            custom_json["dayNightSequence"],
            serde_json::json!({ "mode": "custom", "pattern": ["day", "day", "night"] })
        );
        assert_eq!(
            custom_json["roundSchedule"],
            serde_json::json!(["day", "day", "night", "day", "day", "night"])
        );

        // Open/unlimited scenario (total_rounds == 0) omits roundSchedule on the wire.
        let mut open_game = standard;
        open_game.scenario_config.total_rounds = 0;
        let open_client = to_client_state(&open_game, &player_id);
        assert_eq!(open_client.round_schedule, None);
        let open_json = serde_json::to_value(&open_client).unwrap();
        assert!(open_json.get("roundSchedule").is_none());

        // Darkness is Coming: omits roundSchedule on the wire and tracks darknessFallen.
        let mut dic_cfg = mk_data::scenarios::solo_conquest();
        dic_cfg.day_night_sequence = DayNightSequence::DarknessIsComing;
        let mut dic_game = crate::setup::create_solo_game_with_scenario(
            42,
            Hero::Arythea,
            dic_cfg,
            mk_data::scenarios::SCENARIO_SOLO_CONQUEST,
        );
        assert!(!dic_game.darkness_fallen);
        let dic_game_json = serde_json::to_value(&dic_game).unwrap();
        assert!(
            dic_game_json.get("darkness_fallen").is_none(),
            "GameState must omit darkness_fallen when false"
        );
        let decoded_dic_game: GameState = serde_json::from_value(dic_game_json).unwrap();
        assert!(!decoded_dic_game.darkness_fallen);

        let dic_client = to_client_state(&dic_game, &player_id);
        assert_eq!(
            dic_client.day_night_sequence,
            Some(DayNightSequence::DarknessIsComing)
        );
        assert_eq!(dic_client.round_schedule, None);
        assert!(!dic_client.darkness_fallen);
        let dic_json = serde_json::to_value(&dic_client).unwrap();
        assert_eq!(
            dic_json["dayNightSequence"],
            serde_json::json!({ "mode": "darkness_is_coming" })
        );
        assert!(dic_json.get("roundSchedule").is_none());
        assert!(
            dic_json.get("darknessFallen").is_none(),
            "ClientGameState must omit darknessFallen when false"
        );
        let decoded_dic_client: ClientGameState = serde_json::from_value(dic_json).unwrap();
        assert!(!decoded_dic_client.darkness_fallen);

        dic_game.darkness_fallen = true;
        dic_game.time_of_day = TimeOfDay::Night;
        let dic_game_fallen_json = serde_json::to_value(&dic_game).unwrap();
        assert_eq!(dic_game_fallen_json["darkness_fallen"], serde_json::json!(true));
        let decoded_fallen_game: GameState = serde_json::from_value(dic_game_fallen_json).unwrap();
        assert!(decoded_fallen_game.darkness_fallen);

        let dic_fallen_client = to_client_state(&dic_game, &player_id);
        assert_eq!(dic_fallen_client.round_schedule, None);
        assert!(dic_fallen_client.darkness_fallen);
        let dic_fallen_json = serde_json::to_value(&dic_fallen_client).unwrap();
        assert!(dic_fallen_json.get("roundSchedule").is_none());
        assert_eq!(dic_fallen_json["darknessFallen"], serde_json::json!(true));
        let decoded_fallen_client: ClientGameState =
            serde_json::from_value(dic_fallen_json).unwrap();
        assert!(decoded_fallen_client.darkness_fallen);
    }

    #[test]
    fn client_hex_state_projects_and_filters_ruins_token() {
        let mut state = create_solo_game(42, Hero::Arythea);
        let player_id = state.players[0].id.clone();

        let all_ids = mk_data::ruins_tokens::all_ruins_token_ids();
        let unrevealed_token_id = all_ids[0].clone();
        let revealed_token_id = all_ids[1].clone();
        assert_ne!(unrevealed_token_id, revealed_token_id);

        let hex_keys: Vec<String> = state.map.hexes.keys().cloned().collect();
        assert!(hex_keys.len() >= 3, "starting tile must provide at least 3 hexes");
        let empty_key = hex_keys[0].clone();
        let unrevealed_key = hex_keys[1].clone();
        let revealed_key = hex_keys[2].clone();

        state.map.hexes.get_mut(&empty_key).unwrap().ruins_token = None;
        state.map.hexes.get_mut(&unrevealed_key).unwrap().ruins_token = Some(RuinsToken {
            token_id: unrevealed_token_id.clone(),
            is_revealed: false,
        });
        state.map.hexes.get_mut(&revealed_key).unwrap().ruins_token = Some(RuinsToken {
            token_id: revealed_token_id.clone(),
            is_revealed: true,
        });

        let client = to_client_state(&state, &player_id);

        // 1. Hex without a ruins token projects None and serializes explicit JSON null.
        let empty_hex = &client.map.hexes[&empty_key];
        assert!(empty_hex.ruins_token.is_none());

        // 2. Unrevealed ruins token hides token_id in both struct and JSON.
        let unrevealed_hex = &client.map.hexes[&unrevealed_key];
        let unrevealed = unrevealed_hex
            .ruins_token
            .as_ref()
            .expect("unrevealed ruins token must be projected");
        assert!(!unrevealed.is_revealed);
        assert!(unrevealed.token_id.is_none());

        // 3. Revealed ruins token exposes token_id in both struct and JSON.
        let revealed_hex = &client.map.hexes[&revealed_key];
        let revealed = revealed_hex
            .ruins_token
            .as_ref()
            .expect("revealed ruins token must be projected");
        assert!(revealed.is_revealed);
        assert_eq!(revealed.token_id.as_ref(), Some(&revealed_token_id));

        let json = serde_json::to_value(&client).unwrap();
        let hexes_json = &json["map"]["hexes"];
        assert_eq!(
            hexes_json[&empty_key].get("ruinsToken"),
            Some(&serde_json::Value::Null),
            "empty hex must explicitly serialize ruinsToken: null"
        );
        assert_eq!(
            hexes_json[&unrevealed_key]["ruinsToken"],
            serde_json::json!({ "isRevealed": false, "tokenId": null })
        );
        assert_eq!(
            hexes_json[&revealed_key]["ruinsToken"],
            serde_json::json!({ "isRevealed": true, "tokenId": revealed_token_id.as_str() })
        );

        let raw_json = serde_json::to_string(&hexes_json[&unrevealed_key]).unwrap();
        assert!(
            !raw_json.contains(unrevealed_token_id.as_str()),
            "unrevealed ruins hex JSON must not leak token_id: {raw_json}"
        );

        // 4. Round-trip deserialization back into ClientGameState preserves all three states.
        let round_tripped: ClientGameState = serde_json::from_value(json).unwrap();
        assert!(round_tripped.map.hexes[&empty_key].ruins_token.is_none());
        assert_eq!(
            round_tripped.map.hexes[&unrevealed_key]
                .ruins_token
                .as_ref()
                .map(|rt| (rt.is_revealed, rt.token_id.as_ref())),
            Some((false, None))
        );
        assert_eq!(
            round_tripped.map.hexes[&revealed_key]
                .ruins_token
                .as_ref()
                .map(|rt| (rt.is_revealed, rt.token_id.as_ref())),
            Some((true, Some(&revealed_token_id)))
        );
    }

    #[test]
    fn client_map_projects_overlay_tile_and_omits_when_absent() {
        let mut state = crate::setup::create_solo_game(42, Hero::Arythea);
        let overlay_coord = mk_types::hex::HexCoord::new(1, 0);
        let plain_coord = mk_types::hex::HexCoord::new(0, 0);
        crate::movement::place_overlay_tile(&mut state, OverlayTileType::Necropolis, overlay_coord)
            .unwrap();

        let client_state = to_client_state(&state, &state.players[0].id);
        let overlay_hex = &client_state.map.hexes[&overlay_coord.key()];
        assert_eq!(overlay_hex.overlay_tile, Some(OverlayTileType::Necropolis));
        assert_eq!(
            overlay_hex.site.as_ref().map(|s| s.site_type),
            Some(SiteType::Necropolis)
        );
        let overlay_json = serde_json::to_value(overlay_hex).unwrap();
        assert_eq!(overlay_json.get("overlayTile"), Some(&serde_json::json!("necropolis")));

        let plain_hex = &client_state.map.hexes[&plain_coord.key()];
        assert_eq!(plain_hex.overlay_tile, None);
        let plain_json = serde_json::to_value(plain_hex).unwrap();
        assert!(plain_json.get("overlayTile").is_none());
    }

    #[test]
    fn discard_bonus_reroll_and_deck_placement_expose_owner_metadata_and_redact_for_opponent() {
        let mut state = create_solo_game(42, Hero::Arythea);
        let self_id = state.players[0].id.clone();
        let other_id = PlayerId::from("other_player");

        // 1. DiscardForBonus (WoundOnly and AnyMaxOneWound)
        for (filter, expected_suffix) in [
            (
                mk_types::enums::DiscardForBonusFilter::WoundOnly,
                "(+2 per wound)",
            ),
            (
                mk_types::enums::DiscardForBonusFilter::AnyMaxOneWound,
                "(+2 per card, max 1 wound)",
            ),
        ] {
            state.players[0].pending.active = Some(ActivePending::DiscardForBonus(
                mk_types::pending::PendingDiscardForBonus {
                    source_card_id: CardId::from(mk_data::cards::CARD_STOUT_RESOLVE),
                    choice_options: vec![
                        mk_types::effect::CardEffect::GainMove { amount: 2 },
                        mk_types::effect::CardEffect::GainInfluence { amount: 2 },
                    ],
                    bonus_per_card: 2,
                    max_discards: 2,
                    discard_filter: filter,
                },
            ));
            let self_view = to_client_state(&state, &self_id);
            let self_pending = self_view.players[0].pending.as_ref().unwrap();
            assert_eq!(self_pending.kind, "discard_for_bonus");
            assert_eq!(
                self_pending.options,
                vec![
                    format!("Move 2 {expected_suffix}"),
                    format!("Influence 2 {expected_suffix}"),
                ]
            );
            let other_view = to_client_state(&state, &other_id);
            assert!(other_view.players[0].pending.as_ref().unwrap().options.is_empty());
        }

        // 2. SourceOpeningReroll (matching die color + missing-die fallback)
        let first_die_id = state.source.dice[0].id.clone();
        let first_die_color = state.source.dice[0].color;
        state.players[0].pending.active = Some(ActivePending::SourceOpeningReroll {
            die_id: first_die_id,
        });
        let self_view = to_client_state(&state, &self_id);
        let self_pending = self_view.players[0].pending.as_ref().unwrap();
        assert_eq!(self_pending.kind, "source_opening_reroll");
        assert_eq!(
            self_pending.options,
            vec![format!("Reroll {first_die_color:?} Source die")]
        );
        let other_view = to_client_state(&state, &other_id);
        assert!(other_view.players[0].pending.as_ref().unwrap().options.is_empty());

        // 2b. SourceOpeningDieChoice (owner sees options + heading, opponent sees empty options)
        const SO_DIE_0: &str = "so_die_0";
        const SO_DIE_1: &str = "so_die_1";
        state.players[0].pending.active = Some(ActivePending::SourceOpeningDieChoice {
            owner_id: other_id.clone(),
            options: [
                mk_types::pending::SourceOpeningDieOption {
                    die_id: mk_types::ids::SourceDieId::from(SO_DIE_0),
                    color: BasicManaColor::Green,
                },
                mk_types::pending::SourceOpeningDieOption {
                    die_id: mk_types::ids::SourceDieId::from(SO_DIE_1),
                    color: BasicManaColor::Blue,
                },
            ]
            .into_iter()
            .collect(),
        });
        let die_choice_self = to_client_state(&state, &self_id);
        let die_choice_pending = die_choice_self.players[0].pending.as_ref().unwrap();
        assert_eq!(die_choice_pending.kind, PENDING_KIND_SOURCE_OPENING_DIE_CHOICE);
        assert_eq!(die_choice_pending.label, "Source Opening: choose extra die");
        assert_eq!(
            die_choice_pending.options,
            vec!["Green Source die".to_string(), "Blue Source die".to_string()]
        );
        let die_choice_other = to_client_state(&state, &other_id);
        assert!(die_choice_other.players[0]
            .pending
            .as_ref()
            .unwrap()
            .options
            .is_empty());

        state.players[0].pending.active = Some(ActivePending::SourceOpeningReroll {
            die_id: mk_types::ids::SourceDieId::from("missing_die"),
        });
        let fallback_view = to_client_state(&state, &self_id);
        assert_eq!(
            fallback_view.players[0].pending.as_ref().unwrap().options,
            vec!["Reroll Source die".to_string()]
        );

        // 3. CardEndTurnEffect::OfferDeckPlacement (Top and Bottom, owner-only card_ids & options)
        for (destination, expected_place) in [
            (
                mk_types::effect::CardDeckPosition::Top,
                "Place on top of deck",
            ),
            (
                mk_types::effect::CardDeckPosition::Bottom,
                "Place on bottom of deck",
            ),
        ] {
            state.players[0].pending.active = Some(ActivePending::CardEndTurnEffect(
                mk_types::pending::PendingCardEndTurnEffect {
                    source_card_id: CardId::from(mk_data::cards::CARD_STEADY_TEMPO),
                    effect: mk_types::effect::CardEndTurnEffect::OfferDeckPlacement {
                        destination,
                        requires_non_empty_deck: false,
                    },
                },
            ));
            let self_view = to_client_state(&state, &self_id);
            let self_pending = self_view.players[0].pending.as_ref().unwrap();
            assert_eq!(self_pending.kind, "card_end_turn_effect");
            assert_eq!(
                self_pending.options,
                vec![expected_place.to_string(), "Discard normally".to_string()]
            );
            assert_eq!(
                self_pending.card_ids,
                vec![CardId::from(mk_data::cards::CARD_STEADY_TEMPO)]
            );

            let other_view = to_client_state(&state, &other_id);
            let other_pending = other_view.players[0].pending.as_ref().unwrap();
            assert!(other_pending.options.is_empty());
            assert!(other_pending.card_ids.is_empty());
        }
    }

    #[test]
    fn pvp_unit_stats_and_target_picker_projection() {
        const FIRE_UNIT_ID: &str = "u_fire_0";
        const ICE_UNIT_ID: &str = "u_ice_0";
        const ARMOR_MOD_FIRE_ID: &str = "test_armor_mod_fire";
        const ARMOR_MOD_ICE_ID: &str = "test_armor_mod_ice";
        const STALE_FIRE_UNIT_ID: &str = "u_stale_fire_prev_block";
        const STALE_ICE_UNIT_ID: &str = "u_stale_ice_prev_block";
        const UNRESISTED_UNIT_ID: &str = "u_peasants_no_res";

        let mut state = crate::setup::create_multiplayer_game(
            42,
            &[Hero::Arythea, Hero::Tovak],
            mk_data::scenarios::full_conquest_2p(),
            mk_data::scenarios::SCENARIO_FULL_CONQUEST_2P,
        );
        let p0 = state.players[0].id.clone();
        let p1 = state.players[1].id.clone();

        // Give opponent (p1) two units: Fire Mages (Fire resist) and Ice Golems (Ice resist).
        let fire_uid = UnitInstanceId::from(FIRE_UNIT_ID);
        let ice_uid = UnitInstanceId::from(ICE_UNIT_ID);
        state.players[1].units.clear();
        state.players[1].units.push(PlayerUnit {
            instance_id: fire_uid.clone(),
            unit_id: mk_types::ids::UnitId::from(mk_data::units::UNIT_FIRE_MAGES),
            level: 3,
            state: UnitState::Ready,
            wounded: false,
            used_resistance_this_combat: false,
            used_ability_indices: Vec::new(),
            mana_token: None,
            poisoned: false,
        });
        state.players[1].units.push(PlayerUnit {
            instance_id: ice_uid.clone(),
            unit_id: mk_types::ids::UnitId::from(mk_data::units::UNIT_ICE_GOLEMS),
            level: 2,
            state: UnitState::Ready,
            wounded: false,
            used_resistance_this_combat: false,
            used_ability_indices: Vec::new(),
            mana_token: None,
            poisoned: false,
        });
        let fire_base_armor = mk_data::units::get_unit(mk_data::units::UNIT_FIRE_MAGES)
            .unwrap()
            .armor;
        let ice_base_armor = mk_data::units::get_unit(mk_data::units::UNIT_ICE_GOLEMS)
            .unwrap()
            .armor;

        state.pvp_combat = Some(Box::new(PvpCombatState {
            aggressor_id: p0.clone(),
            aggressor_idx: 0,
            defender_id: p1.clone(),
            defender_idx: 1,
            combat_hex_coord: mk_types::hex::HexCoord::new(1, 0),
            aggressor_origin: Some(mk_types::hex::HexCoord::new(0, 0)),
            is_at_fortified_site: false,
            phase: PvpCombatPhase::Melee,
            sub_phase: PvpSubPhase::Block,
            current_attacker_id: Some(p1.clone()),
            defender_attendance: Some(PvpDefenderAttendance::Partial),
            consecutive_passes: 0,
            pre_attendance_plunder_checked: true,
            pending_attack: Some(PvpPendingAttack {
                elements: ElementalValues {
                    fire: 6,
                    ..Default::default()
                },
                total_attack: 6,
                remaining_damage: 6,
                block_applied: 0,
                is_melee: true,
                attacking_unit_ids: vec![fire_uid.clone(), ice_uid.clone()],
                contributions: vec![
                    PvpUnitContribution {
                        unit_instance_id: fire_uid.clone(),
                        elements: ElementalValues {
                            fire: 3,
                            ..Default::default()
                        },
                        prevented: false,
                    },
                    PvpUnitContribution {
                        unit_instance_id: ice_uid.clone(),
                        elements: ElementalValues {
                            fire: 3,
                            ..Default::default()
                        },
                        prevented: false,
                    },
                ],
                hero_contributed: false,
                taunt_redirect_unit_id: None,
                mana_spent: 1,
            }),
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

        // Apply -1 armor modifier from CARD_SHIELD_BASH (Blue) to both Fire Mages and Ice Golems.
        // Blue card modifiers apply to Fire Mages (not Ice-resistant) and are excluded on Ice Golems (Ice-resistant).
        for (mod_id, target_uid) in [(ARMOR_MOD_FIRE_ID, &fire_uid), (ARMOR_MOD_ICE_ID, &ice_uid)] {
            crate::modifiers::push_modifier(
                &mut state,
                0,
                mod_id,
                mk_types::modifier::ModifierSource::Card {
                    card_id: CardId::from(mk_data::cards::CARD_SHIELD_BASH),
                    player_id: p0.clone(),
                },
                mk_types::modifier::ModifierDuration::Combat,
                mk_types::modifier::ModifierScope::OneEnemy {
                    enemy_id: target_uid.as_str().to_string(),
                },
                mk_types::modifier::ModifierEffect::EnemyStat {
                    stat: mk_types::modifier::EnemyStat::Armor,
                    amount: -1,
                    minimum: 1,
                    attack_index: None,
                    per_resistance: false,
                    fortified_amount: None,
                    exclude_resistance: None,
                },
            );
        }

        // Make p0 the current attacker so p1 is blocker and gets damage_cost computed.
        state.pvp_combat.as_deref_mut().unwrap().current_attacker_id = Some(p0.clone());
        let view_stats = to_client_state(&state, &p0);
        let pvp_view = view_stats.pvp_combat.as_ref().unwrap();
        let fire_stats = pvp_view.unit_stats.get(&fire_uid).unwrap();
        assert_eq!(fire_stats.effective_armor, fire_base_armor.saturating_sub(1).max(1));
        assert!(fire_stats
            .effective_resistances
            .contains(&ResistanceElement::Fire));
        assert_eq!(fire_stats.damage_cost, Some(fire_stats.effective_armor * 2));
        let ice_stats = pvp_view.unit_stats.get(&ice_uid).unwrap();
        assert_eq!(ice_stats.effective_armor, ice_base_armor);
        assert_eq!(ice_stats.damage_cost, Some(ice_base_armor));

        // 1. SelectCombatEnemy with Red card excludes Fire-resistant unit.
        state.pvp_combat.as_deref_mut().unwrap().current_attacker_id = Some(p1.clone());
        state.players[0].pending.active = Some(ActivePending::SelectCombatEnemy {
            unit_instance_id: None,
            card_id: Some(CardId::from(mk_data::cards::CARD_RAGE)),
            unit_mana_cost: None,
            eligible_enemy_ids: vec![ice_uid.as_str().to_string()],
            template: mk_types::pending::SelectEnemyTemplate::default(),
            continuation: Vec::new(),
        });
        let self_picker = to_client_state(&state, &p0).players[0]
            .pending
            .as_ref()
            .unwrap()
            .pvp_target_picker
            .clone()
            .unwrap();
        assert_eq!(self_picker.kind, ClientPvpTargetPickerKind::SelectCombatEnemy);
        assert_eq!(self_picker.excluded_resistance, Some(ResistanceElement::Fire));
        assert_eq!(self_picker.excluded_unit_ids, vec![fire_uid.clone()]);
        assert_eq!(self_picker.options.len(), 1);
        assert_eq!(self_picker.options[0].unit_instance_id, Some(ice_uid.clone()));
        assert!(
            to_client_state(&state, &p1).players[0]
                .pending
                .as_ref()
                .unwrap()
                .pvp_target_picker
                .is_none(),
            "pvp_target_picker must be redacted for opponent"
        );

        // 2. SelectCombatEnemy with Blue mana excludes Ice-resistant unit.
        state.players[0].pending.active = Some(ActivePending::SelectCombatEnemy {
            unit_instance_id: None,
            card_id: None,
            unit_mana_cost: Some(BasicManaColor::Blue),
            eligible_enemy_ids: vec![fire_uid.as_str().to_string()],
            template: mk_types::pending::SelectEnemyTemplate::default(),
            continuation: Vec::new(),
        });
        let blue_picker = to_client_state(&state, &p0).players[0]
            .pending
            .as_ref()
            .unwrap()
            .pvp_target_picker
            .clone()
            .unwrap();
        assert_eq!(blue_picker.excluded_resistance, Some(ResistanceElement::Ice));
        assert_eq!(blue_picker.excluded_unit_ids, vec![ice_uid.clone()]);

        // 3. KnowYourPreyTarget with unit and opponent attack sentinel.
        state.players[0].pending.active = Some(ActivePending::Choice(PendingChoice {
            card_id: None,
            skill_id: None,
            unit_instance_id: None,
            options: vec![
                mk_types::effect::CardEffect::Noop,
                mk_types::effect::CardEffect::Noop,
            ],
            continuation: Vec::new(),
            movement_bonus_applied: false,
            resolution: ChoiceResolution::KnowYourPreyTarget {
                eligible_enemy_ids: vec![fire_uid.as_str().to_string(), p1.as_str().to_string()],
            },
        }));
        let kyp_picker = to_client_state(&state, &p0).players[0]
            .pending
            .as_ref()
            .unwrap()
            .pvp_target_picker
            .clone()
            .unwrap();
        assert_eq!(kyp_picker.kind, ClientPvpTargetPickerKind::KnowYourPreyTarget);
        assert_eq!(kyp_picker.options.len(), 2);
        assert_eq!(kyp_picker.options[0].unit_instance_id, Some(fire_uid.clone()));
        assert!(kyp_picker.options[1].is_opponent_attack);

        // 4. PvpBlockEffectTarget: BurningShieldWound & ShieldBashArmor.
        // Add real unwounded resistant units to opponent's roster that did NOT attack in this block,
        // and place them in blocked_units_by_player (not candidate_unit_ids).
        let stale_fire_uid = UnitInstanceId::from(STALE_FIRE_UNIT_ID);
        let stale_ice_uid = UnitInstanceId::from(STALE_ICE_UNIT_ID);
        state.players[1].units.push(PlayerUnit {
            instance_id: stale_fire_uid.clone(),
            unit_id: mk_types::ids::UnitId::from(mk_data::units::UNIT_FIRE_MAGES),
            level: 3,
            state: UnitState::Ready,
            wounded: false,
            used_resistance_this_combat: false,
            used_ability_indices: Vec::new(),
            mana_token: None,
            poisoned: false,
        });
        state.players[1].units.push(PlayerUnit {
            instance_id: stale_ice_uid.clone(),
            unit_id: mk_types::ids::UnitId::from(mk_data::units::UNIT_ICE_GOLEMS),
            level: 2,
            state: UnitState::Ready,
            wounded: false,
            used_resistance_this_combat: false,
            used_ability_indices: Vec::new(),
            mana_token: None,
            poisoned: false,
        });
        state
            .pvp_combat
            .as_deref_mut()
            .unwrap()
            .blocked_units_by_player
            .insert(
                p0.clone(),
                vec![
                    stale_fire_uid.clone(),
                    stale_ice_uid.clone(),
                    fire_uid.clone(),
                    ice_uid.clone(),
                ],
            );
        state.players[0].pending.active = Some(ActivePending::Choice(PendingChoice {
            card_id: Some(CardId::from(mk_data::cards::CARD_BURNING_SHIELD)),
            skill_id: None,
            unit_instance_id: None,
            options: vec![mk_types::effect::CardEffect::Noop],
            continuation: Vec::new(),
            movement_bonus_applied: false,
            resolution: ChoiceResolution::PvpBlockEffectTarget {
                kind: PvpBlockEffectTargetKind::BurningShieldWound,
                eligible_unit_ids: vec![ice_uid.clone()],
                candidate_unit_ids: vec![fire_uid.clone(), ice_uid.clone()],
                remaining_burning_destroys: 0,
                follow_up_shield_bash: None,
            },
        }));
        let bs_picker = to_client_state(&state, &p0).players[0]
            .pending
            .as_ref()
            .unwrap()
            .pvp_target_picker
            .clone()
            .unwrap();
        assert_eq!(bs_picker.kind, ClientPvpTargetPickerKind::BurningShieldWound);
        assert_eq!(bs_picker.excluded_resistance, Some(ResistanceElement::Fire));
        assert_eq!(bs_picker.excluded_unit_ids, vec![fire_uid.clone()]);
        assert!(!bs_picker.excluded_unit_ids.contains(&stale_fire_uid));
        assert!(!bs_picker.excluded_unit_ids.contains(&stale_ice_uid));

        state.players[0].pending.active = Some(ActivePending::Choice(PendingChoice {
            card_id: Some(CardId::from(mk_data::cards::CARD_SHIELD_BASH)),
            skill_id: None,
            unit_instance_id: None,
            options: vec![mk_types::effect::CardEffect::Noop],
            continuation: Vec::new(),
            movement_bonus_applied: false,
            resolution: ChoiceResolution::PvpBlockEffectTarget {
                kind: PvpBlockEffectTargetKind::ShieldBashArmor { excess: 3 },
                eligible_unit_ids: vec![fire_uid.clone()],
                candidate_unit_ids: vec![fire_uid.clone(), ice_uid.clone()],
                remaining_burning_destroys: 0,
                follow_up_shield_bash: None,
            },
        }));
        let sb_picker = to_client_state(&state, &p0).players[0]
            .pending
            .as_ref()
            .unwrap()
            .pvp_target_picker
            .clone()
            .unwrap();
        assert_eq!(sb_picker.kind, ClientPvpTargetPickerKind::ShieldBashArmor);
        assert_eq!(sb_picker.excluded_resistance, Some(ResistanceElement::Ice));
        assert_eq!(sb_picker.armor_reduction, Some(3));
        assert_eq!(sb_picker.excluded_unit_ids, vec![ice_uid.clone()]);
        assert!(!sb_picker.excluded_unit_ids.contains(&stale_fire_uid));
        assert!(!sb_picker.excluded_unit_ids.contains(&stale_ice_uid));

        // Verify empty effective_resistances serializes explicitly as [] (not omitted).
        let unresisted_uid = UnitInstanceId::from(UNRESISTED_UNIT_ID);
        state.players[1].units.push(PlayerUnit {
            instance_id: unresisted_uid.clone(),
            unit_id: mk_types::ids::UnitId::from(mk_data::units::UNIT_PEASANTS),
            level: 1,
            state: UnitState::Ready,
            wounded: false,
            used_resistance_this_combat: false,
            used_ability_indices: Vec::new(),
            mana_token: None,
            poisoned: false,
        });
        let json_view = serde_json::to_value(to_client_state(&state, &p0)).unwrap();
        assert_eq!(
            json_view["pvpCombat"]["unitStats"][unresisted_uid.as_str()]["effectiveResistances"],
            serde_json::json!([])
        );

        // 5. WingsOfNightTarget with targets_so_far > 0 emits leading Done option.
        state.players[0].pending.active = Some(ActivePending::Choice(PendingChoice {
            card_id: None,
            skill_id: None,
            unit_instance_id: None,
            options: vec![
                mk_types::effect::CardEffect::Noop,
                mk_types::effect::CardEffect::Noop,
            ],
            continuation: Vec::new(),
            movement_bonus_applied: false,
            resolution: ChoiceResolution::WingsOfNightTarget {
                eligible_enemy_ids: vec![fire_uid.as_str().to_string()],
                targets_so_far: 1,
            },
        }));
        let won_picker = to_client_state(&state, &p0).players[0]
            .pending
            .as_ref()
            .unwrap()
            .pvp_target_picker
            .clone()
            .unwrap();
        assert_eq!(won_picker.kind, ClientPvpTargetPickerKind::WingsOfNightTarget);
        assert_eq!(won_picker.targets_so_far, Some(1));
        assert!(won_picker.options[0].is_done);
        assert_eq!(won_picker.options[0].choice_index, 0);
        assert_eq!(won_picker.options[1].choice_index, 1);
        assert_eq!(won_picker.options[1].unit_instance_id, Some(fire_uid.clone()));

        // 5b. BannerOfFearTarget with targets_so_far > 0 emits leading Done option.
        state.players[0].pending.active = Some(ActivePending::Choice(PendingChoice {
            card_id: None,
            skill_id: None,
            unit_instance_id: None,
            options: vec![
                mk_types::effect::CardEffect::Noop,
                mk_types::effect::CardEffect::Noop,
            ],
            continuation: Vec::new(),
            movement_bonus_applied: false,
            resolution: ChoiceResolution::BannerOfFearTarget {
                eligible_enemy_ids: vec![fire_uid.as_str().to_string()],
                targets_so_far: 1,
                max_targets: 3,
            },
        }));
        let bof_picker = to_client_state(&state, &p0).players[0]
            .pending
            .as_ref()
            .unwrap()
            .pvp_target_picker
            .clone()
            .unwrap();
        assert_eq!(bof_picker.kind, ClientPvpTargetPickerKind::BannerOfFearTarget);
        assert_eq!(bof_picker.targets_so_far, Some(1));
        assert!(bof_picker.options[0].is_done);
        assert_eq!(bof_picker.options[0].choice_index, 0);
        assert_eq!(bof_picker.options[1].choice_index, 1);
        assert_eq!(bof_picker.options[1].unit_instance_id, Some(fire_uid.clone()));

        // 6. PossessEnemyTarget.
        state.players[0].pending.active = Some(ActivePending::Choice(PendingChoice {
            card_id: None,
            skill_id: None,
            unit_instance_id: None,
            options: vec![mk_types::effect::CardEffect::Noop],
            continuation: Vec::new(),
            movement_bonus_applied: false,
            resolution: ChoiceResolution::PossessEnemyTarget {
                eligible_enemy_ids: vec![ice_uid.as_str().to_string()],
            },
        }));
        let pos_picker = to_client_state(&state, &p0).players[0]
            .pending
            .as_ref()
            .unwrap()
            .pvp_target_picker
            .clone()
            .unwrap();
        assert_eq!(pos_picker.kind, ClientPvpTargetPickerKind::PossessEnemyTarget);
        assert_eq!(pos_picker.options[0].unit_instance_id, Some(ice_uid));
    }

    #[test]
    fn client_player_exposes_bonds_unit_instance_id_and_preserves_raw_command_tokens() {
        const SPECTATOR_ID: &str = "spectator";
        const BOUND_UNIT_INSTANCE: &str = "unit_0";
        let mut state = create_solo_game(42, Hero::Norowas);
        crate::setup::place_initial_tiles(&mut state);
        let self_id = state.players[0].id.clone();
        let other_id = PlayerId::from(SPECTATOR_ID);
        state.players[0]
            .skills
            .push(SkillId::from(mk_data::skills::SKILL_NOROWAS_BONDS_OF_LOYALTY));

        // When Bonds slot is empty: field is None and omitted from serialized JSON.
        let empty_view = to_client_state(&state, &self_id);
        assert_eq!(empty_view.players[0].command_tokens, 1);
        assert_eq!(empty_view.players[0].bonds_of_loyalty_unit_instance_id, None);
        let empty_json = serde_json::to_value(&empty_view.players[0]).unwrap();
        assert!(empty_json.get("bondsOfLoyaltyUnitInstanceId").is_none());

        // When Bonds slot is occupied: exposed for both self and opponents, command_tokens stays raw.
        let bound_id = mk_types::ids::UnitInstanceId::from(BOUND_UNIT_INSTANCE);
        state.players[0].bonds_of_loyalty_unit_instance_id = Some(bound_id.clone());
        let self_view = to_client_state(&state, &self_id);
        let other_view = to_client_state(&state, &other_id);
        assert_eq!(self_view.players[0].command_tokens, 1);
        assert_eq!(
            self_view.players[0].bonds_of_loyalty_unit_instance_id.as_ref(),
            Some(&bound_id)
        );
        assert_eq!(
            other_view.players[0].bonds_of_loyalty_unit_instance_id.as_ref(),
            Some(&bound_id)
        );
        let bound_json = serde_json::to_value(&self_view.players[0]).unwrap();
        assert_eq!(bound_json["bondsOfLoyaltyUnitInstanceId"], BOUND_UNIT_INSTANCE);
    }

    #[test]
    fn client_player_site_interaction_blocked_by_reputation_matches_engine_rules() {
        use mk_data::sites::X_SPACE_REPUTATION;
        use mk_data::skills::SKILL_KRANG_ARCANE_DISGUISE;
        use mk_data::units::UNIT_MAGIC_FAMILIARS;
        use mk_types::ids::{ModifierId, UnitId};
        use mk_types::modifier::{
            ActiveModifier, ModifierDuration, ModifierEffect, ModifierScope, ModifierSource,
            RuleOverride,
        };

        let mut state = create_solo_game(7, Hero::Tovak);
        crate::setup::place_initial_tiles(&mut state);
        state.phase = GamePhase::Round;
        state.round_phase = RoundPhase::PlayerTurns;
        let pos = state.players[0].position.expect("player has starting position");
        let self_id = state.players[0].id.clone();
        let other_id = PlayerId::from("spectator");

        let set_site = |state: &mut GameState, site_type: SiteType, is_conquered: bool, is_burned: bool, owner: Option<PlayerId>| {
            state.map.hexes.get_mut(&pos.key()).unwrap().site = Some(Site {
                site_type,
                owner,
                is_conquered,
                is_burned,
                city_color: None,
                mine_color: None,
                deep_mine_colors: None,
                is_secret: false,
            });
        };

        // Monastery at -7: flagged for self, omitted for spectator, unflagged at -6 or when burned.
        state.players[0].reputation = X_SPACE_REPUTATION;
        set_site(&mut state, SiteType::Monastery, false, false, None);
        let self_view = to_client_state(&state, &self_id);
        let other_view = to_client_state(&state, &other_id);
        assert!(self_view.players[0].site_interaction_blocked_by_reputation);
        assert!(!other_view.players[0].site_interaction_blocked_by_reputation);
        let self_json = serde_json::to_value(&self_view.players[0]).unwrap();
        assert_eq!(self_json["siteInteractionBlockedByReputation"], true);

        state.players[0].reputation = X_SPACE_REPUTATION + 1;
        let above_floor = to_client_state(&state, &self_id);
        assert!(!above_floor.players[0].site_interaction_blocked_by_reputation);
        let above_json = serde_json::to_value(&above_floor.players[0]).unwrap();
        assert!(above_json.get("siteInteractionBlockedByReputation").is_none());

        state.players[0].reputation = X_SPACE_REPUTATION;
        set_site(&mut state, SiteType::Monastery, false, true, None);
        assert!(!to_client_state(&state, &self_id).players[0].site_interaction_blocked_by_reputation);

        // Inhabited site accessibility matrix.
        set_site(&mut state, SiteType::Village, false, false, None);
        assert!(to_client_state(&state, &self_id).players[0].site_interaction_blocked_by_reputation);

        set_site(&mut state, SiteType::RefugeeCamp, false, false, None);
        assert!(to_client_state(&state, &self_id).players[0].site_interaction_blocked_by_reputation);

        set_site(&mut state, SiteType::Keep, false, false, None);
        assert!(!to_client_state(&state, &self_id).players[0].site_interaction_blocked_by_reputation);
        set_site(&mut state, SiteType::Keep, true, false, Some(self_id.clone()));
        assert!(to_client_state(&state, &self_id).players[0].site_interaction_blocked_by_reputation);
        set_site(&mut state, SiteType::Keep, true, false, Some(other_id.clone()));
        assert!(!to_client_state(&state, &self_id).players[0].site_interaction_blocked_by_reputation);

        set_site(&mut state, SiteType::MageTower, false, false, None);
        assert!(!to_client_state(&state, &self_id).players[0].site_interaction_blocked_by_reputation);
        set_site(&mut state, SiteType::MageTower, true, false, Some(self_id.clone()));
        assert!(to_client_state(&state, &self_id).players[0].site_interaction_blocked_by_reputation);

        set_site(&mut state, SiteType::City, false, false, None);
        assert!(!to_client_state(&state, &self_id).players[0].site_interaction_blocked_by_reputation);
        set_site(&mut state, SiteType::City, true, false, Some(self_id.clone()));
        assert!(to_client_state(&state, &self_id).players[0].site_interaction_blocked_by_reputation);
        state.scenario_config.destroyed_cities = true;
        assert!(!to_client_state(&state, &self_id).players[0].site_interaction_blocked_by_reputation);
        state.scenario_config.destroyed_cities = false;

        set_site(&mut state, SiteType::Dungeon, false, false, None);
        assert!(!to_client_state(&state, &self_id).players[0].site_interaction_blocked_by_reputation);

        // Magical Glade only counts when a glade-recruitable unit is in the offer.
        set_site(&mut state, SiteType::MagicalGlade, false, false, None);
        state.offers.units.clear();
        assert!(!to_client_state(&state, &self_id).players[0].site_interaction_blocked_by_reputation);
        state.offers.units.push(UnitId::from(UNIT_MAGIC_FAMILIARS));
        assert!(to_client_state(&state, &self_id).players[0].site_interaction_blocked_by_reputation);

        // Adjacent conquered Volkare's Camp counts even on an empty hex.
        state.map.hexes.get_mut(&pos.key()).unwrap().site = None;
        state.volkare_camp = Some(VolkareCampState {
            coord: mk_types::hex::HexCoord::new(pos.q + 1, pos.r),
            level: 5,
            is_conquered: true,
            pursued_hexes: Default::default(),
        });
        assert!(to_client_state(&state, &self_id).players[0].site_interaction_blocked_by_reputation);
        state.volkare_camp = None;

        // Blocking turn flags and IgnoreReputation suppress the flag; mid-interaction still flags.
        set_site(&mut state, SiteType::Monastery, false, false, None);
        for flag in [
            PlayerFlags::IS_RESTING,
            PlayerFlags::HAS_RESTED_THIS_TURN,
            PlayerFlags::HAS_TAKEN_ACTION_THIS_TURN,
            PlayerFlags::KNOCKED_OUT,
            PlayerFlags::IS_PEACEFUL_MOMENT_HEALING,
        ] {
            state.players[0].flags.insert(flag);
            assert!(
                !to_client_state(&state, &self_id).players[0].site_interaction_blocked_by_reputation,
                "flag {flag:?} must suppress site_interaction_blocked_by_reputation"
            );
            state.players[0].flags.remove(flag);
        }

        // Mid-interaction drop to -7: `apply_begin_interaction` sets both flags together.
        state.players[0]
            .flags
            .insert(PlayerFlags::IS_INTERACTING | PlayerFlags::HAS_TAKEN_ACTION_THIS_TURN);
        assert!(to_client_state(&state, &self_id).players[0].site_interaction_blocked_by_reputation);
        state.players[0]
            .flags
            .remove(PlayerFlags::IS_INTERACTING | PlayerFlags::HAS_TAKEN_ACTION_THIS_TURN);

        // Playable-hand control vs non-reputation turn restrictions (all-Wounds / forced-forfeit).
        state.players[0].hand = vec![CardId::from(mk_data::cards::CARD_MARCH)];
        assert!(to_client_state(&state, &self_id).players[0].site_interaction_blocked_by_reputation);

        state.players[0].hand = vec![CardId::from(mk_data::cards::CARD_WOUND)];
        assert!(crate::legal_actions::utils::all_wounds_blocks_turn(
            &state,
            &state.players[0]
        ));
        assert!(!to_client_state(&state, &self_id).players[0].site_interaction_blocked_by_reputation);

        state.players[0].hand.clear();
        state.players[0].deck.clear();
        assert!(crate::legal_actions::utils::must_forfeit_or_announce(
            &state,
            &state.players[0]
        ));
        assert!(!to_client_state(&state, &self_id).players[0].site_interaction_blocked_by_reputation);

        state.players[0].hand = vec![CardId::from(mk_data::cards::CARD_MARCH)];

        // Non-PlayerTurns phase, immediate-spend mana window (e.g. Arythea Invocation),
        // and blocking pending choice independently suppress interaction.
        state.round_phase = RoundPhase::TacticsSelection;
        assert!(!to_client_state(&state, &self_id).players[0].site_interaction_blocked_by_reputation);
        state.round_phase = RoundPhase::PlayerTurns;

        state.players[0].pure_mana.push(ManaToken {
            color: ManaColor::Red,
            source: ManaTokenSource::Immediate,
            cannot_power_spells: false,
        });
        assert!(state.players[0].has_immediate_spend_mana());
        assert!(!to_client_state(&state, &self_id).players[0].site_interaction_blocked_by_reputation);
        state.players[0].pure_mana.clear();

        state.players[0].pending.active = Some(ActivePending::PlunderDecision);
        assert!(!to_client_state(&state, &self_id).players[0].site_interaction_blocked_by_reputation);
        state.players[0].pending.active = None;

        // RuleOverride::IgnoreReputation (Arcane Disguise) lifts the X-space block.
        state.active_modifiers.push(ActiveModifier {
            id: ModifierId::from("mod_ignore_rep"),
            source: ModifierSource::Skill {
                skill_id: SkillId::from(SKILL_KRANG_ARCANE_DISGUISE),
                player_id: self_id.clone(),
            },
            duration: ModifierDuration::Turn,
            scope: ModifierScope::SelfScope,
            effect: ModifierEffect::RuleOverride {
                rule: RuleOverride::IgnoreReputation,
            },
            created_at_round: state.round,
            created_by_player_id: self_id.clone(),
        });
        assert!(!to_client_state(&state, &self_id).players[0].site_interaction_blocked_by_reputation);
        state.active_modifiers.clear();

        // Shared non-exempt hex in multiplayer blocks interaction regardless of reputation.
        let mut mp_state = crate::setup::create_two_player_game(7, Hero::Tovak, Hero::Arythea);
        crate::setup::place_initial_tiles(&mut mp_state);
        mp_state.phase = GamePhase::Round;
        mp_state.round_phase = RoundPhase::PlayerTurns;
        let mp_pos = mp_state.players[0].position.unwrap();
        let mp_self_id = mp_state.players[0].id.clone();
        mp_state.players[0].reputation = X_SPACE_REPUTATION;
        mp_state.players[1].position = Some(mp_pos);
        mp_state.map.hexes.get_mut(&mp_pos.key()).unwrap().site = Some(Site {
            site_type: SiteType::Monastery,
            owner: None,
            is_conquered: false,
            is_burned: false,
            city_color: None,
            mine_color: None,
            deep_mine_colors: None,
            is_secret: false,
        });
        assert!(!to_client_state(&mp_state, &mp_self_id).players[0].site_interaction_blocked_by_reputation);
    }

    #[test]
    fn combat_unit_restrictions_project_all_modes_and_serde_defaults() {
        use mk_data::enemies::ENEMY_ORC_TRACKER;
        use mk_data::units::{UNIT_PEASANTS, UNIT_UTEM_GUARDSMEN};

        let make_two_unit_state = || {
            let mut state = crate::setup::create_solo_game(42, Hero::Norowas);
            crate::setup::place_initial_tiles(&mut state);
            state.phase = GamePhase::Round;
            state.round_phase = RoundPhase::PlayerTurns;
            push_test_unit(&mut state, UNIT_0, UNIT_PEASANTS);
            push_test_unit(&mut state, UNIT_1, UNIT_UTEM_GUARDSMEN);
            state
        };

        // 1. Standard combat: all units allowed, optional fields omitted in JSON.
        let mut standard = make_two_unit_state();
        enter_single_enemy_combat(
            &mut standard,
            ENEMY_ORC_TRACKER,
            crate::combat::EnterCombatOptions::default(),
        );
        let viewer = standard.players[0].id.clone();
        let c = to_client_state(&standard, &viewer).combat.expect("combat");
        assert!(c.units_allowed);
        assert_eq!(c.allowed_unit_instance_id, None);
        assert_eq!(c.disallowed_unit_instance_ids, None);
        let standard_json = serde_json::to_value(&c).expect("serialize ClientCombatState");
        assert_eq!(standard_json.get("unitsAllowed"), Some(&serde_json::json!(true)));
        assert!(standard_json.get("allowedUnitInstanceId").is_none());
        assert!(standard_json.get("disallowedUnitInstanceIds").is_none());

        // 2. Burn Monastery without Bonds of Loyalty: all units disallowed.
        let mut burn = make_two_unit_state();
        enter_single_enemy_combat(
            &mut burn,
            ENEMY_ORC_TRACKER,
            crate::combat::EnterCombatOptions {
                units_allowed: false,
                combat_context: CombatContext::BurnMonastery,
                ..Default::default()
            },
        );
        let c = to_client_state(&burn, &viewer).combat.expect("combat");
        assert!(!c.units_allowed);
        assert_eq!(c.allowed_unit_instance_id, None);
        assert_eq!(
            c.disallowed_unit_instance_ids,
            Some(vec![
                UnitInstanceId::from(UNIT_0),
                UnitInstanceId::from(UNIT_1),
            ])
        );

        // 3. Burn Monastery / Dungeon WITH Bonds of Loyalty: bound unit omitted.
        let mut dungeon_bonds = make_two_unit_state();
        dungeon_bonds.players[0].bonds_of_loyalty_unit_instance_id =
            Some(UnitInstanceId::from(UNIT_1));
        enter_single_enemy_combat(
            &mut dungeon_bonds,
            ENEMY_ORC_TRACKER,
            crate::combat::EnterCombatOptions {
                units_allowed: false,
                ..Default::default()
            },
        );
        let c = to_client_state(&dungeon_bonds, &viewer).combat.expect("combat");
        assert!(!c.units_allowed);
        assert_eq!(c.allowed_unit_instance_id, None);
        assert_eq!(
            c.disallowed_unit_instance_ids,
            Some(vec![UnitInstanceId::from(UNIT_0)])
        );

        // 3b. Dungeon where the ONLY owned unit is bound to Bonds of Loyalty: disallowed list omitted.
        let mut dungeon_bonds_only = crate::setup::create_solo_game(42, Hero::Norowas);
        crate::setup::place_initial_tiles(&mut dungeon_bonds_only);
        dungeon_bonds_only.phase = GamePhase::Round;
        dungeon_bonds_only.round_phase = RoundPhase::PlayerTurns;
        push_test_unit(&mut dungeon_bonds_only, UNIT_0, UNIT_PEASANTS);
        dungeon_bonds_only.players[0].bonds_of_loyalty_unit_instance_id =
            Some(UnitInstanceId::from(UNIT_0));
        enter_single_enemy_combat(
            &mut dungeon_bonds_only,
            ENEMY_ORC_TRACKER,
            crate::combat::EnterCombatOptions {
                units_allowed: false,
                ..Default::default()
            },
        );
        let c = to_client_state(&dungeon_bonds_only, &viewer).combat.expect("combat");
        assert!(!c.units_allowed);
        assert_eq!(c.allowed_unit_instance_id, None);
        assert_eq!(c.disallowed_unit_instance_ids, None);

        // 4. Maze/Labyrinth with 1 chosen unit: only non-chosen units disallowed.
        let mut maze_one = make_two_unit_state();
        enter_single_enemy_combat(
            &mut maze_one,
            ENEMY_ORC_TRACKER,
            crate::combat::EnterCombatOptions {
                units_allowed: true,
                allowed_unit_instance_id: Some(UnitInstanceId::from(UNIT_0)),
                combat_context: CombatContext::MazeOrLabyrinth,
                ..Default::default()
            },
        );
        let c = to_client_state(&maze_one, &viewer).combat.expect("combat");
        assert!(c.units_allowed);
        assert_eq!(c.allowed_unit_instance_id, Some(UnitInstanceId::from(UNIT_0)));
        assert_eq!(
            c.disallowed_unit_instance_ids,
            Some(vec![UnitInstanceId::from(UNIT_1)])
        );

        // 5. Maze/Labyrinth with 0 chosen units AND Bonds owned: Bonds IS disallowed.
        let mut maze_zero = make_two_unit_state();
        maze_zero.players[0].bonds_of_loyalty_unit_instance_id =
            Some(UnitInstanceId::from(UNIT_1));
        enter_single_enemy_combat(
            &mut maze_zero,
            ENEMY_ORC_TRACKER,
            crate::combat::EnterCombatOptions {
                units_allowed: false,
                allowed_unit_instance_id: None,
                combat_context: CombatContext::MazeOrLabyrinth,
                ..Default::default()
            },
        );
        let c = to_client_state(&maze_zero, &viewer).combat.expect("combat");
        assert!(!c.units_allowed);
        assert_eq!(c.allowed_unit_instance_id, None);
        assert_eq!(
            c.disallowed_unit_instance_ids,
            Some(vec![
                UnitInstanceId::from(UNIT_0),
                UnitInstanceId::from(UNIT_1),
            ])
        );

        // 6. Legacy JSON omitting unitsAllowed defaults to true and optional fields None.
        let legacy_json = serde_json::json!({
            "phase": "block",
            "enemies": [],
            "woundsThisCombat": 0,
            "fameGained": 0,
            "isAtFortifiedSite": false,
            "declaredAttackTargets": null,
            "declaredAttackType": null,
            "declaredAttackArmorNeeded": null
        });
        let deserialized: ClientCombatState =
            serde_json::from_value(legacy_json).expect("legacy ClientCombatState deserializes");
        assert!(deserialized.units_allowed);
        assert_eq!(deserialized.allowed_unit_instance_id, None);
        assert_eq!(deserialized.disallowed_unit_instance_ids, None);
    }

    #[test]
    fn client_player_recruit_discounts_reflect_active_modifiers_and_omit_when_empty() {
        use mk_data::cards::CARD_CHARM;
        use mk_types::ids::ModifierId;
        use mk_types::modifier::{
            ActiveModifier, ModifierDuration, ModifierEffect, ModifierScope, ModifierSource,
        };

        let mut state = create_solo_game(42, Hero::Krang);
        let player_id = state.players[0].id.clone();

        // Empty when no RecruitDiscount modifiers are active (and omitted in JSON).
        let empty_client = to_client_state(&state, &player_id);
        assert!(empty_client.players[0].recruit_discounts.is_empty());
        let empty_json = serde_json::to_value(&empty_client.players[0]).unwrap();
        assert!(
            empty_json.get("recruitDiscounts").is_none(),
            "empty recruitDiscounts must be omitted from JSON"
        );

        // Zero-value discounts are ignored; first non-penalizing (Charm) and first penalizing
        // (Ruthless Coercion) are preserved in order; extras of the same kind are skipped.
        let push_discount = |state: &mut GameState, id: &str, discount: u32, rep: i32| {
            state.active_modifiers.push(ActiveModifier {
                id: ModifierId::from(id),
                source: ModifierSource::Card {
                    card_id: CardId::from(CARD_CHARM),
                    player_id: player_id.clone(),
                },
                duration: ModifierDuration::Turn,
                scope: ModifierScope::SelfScope,
                effect: ModifierEffect::RecruitDiscount {
                    discount,
                    reputation_change: rep,
                },
                created_at_round: state.round,
                created_by_player_id: player_id.clone(),
            });
        };
        push_discount(&mut state, "mod_zero", 0, 0);
        push_discount(&mut state, "mod_charm", 3, 0);
        push_discount(&mut state, "mod_charm_extra", 5, 0);
        push_discount(&mut state, "mod_coercion", 2, -1);
        push_discount(&mut state, "mod_coercion_extra", 4, -2);

        let client = to_client_state(&state, &player_id);
        assert_eq!(
            client.players[0].recruit_discounts,
            vec![
                ClientRecruitDiscount {
                    discount: 3,
                    reputation_change: 0,
                },
                ClientRecruitDiscount {
                    discount: 2,
                    reputation_change: -1,
                },
            ]
        );
        let json = serde_json::to_value(&client.players[0]).unwrap();
        assert_eq!(
            json.get("recruitDiscounts").unwrap(),
            &serde_json::json!([
                { "discount": 3, "reputationChange": 0 },
                { "discount": 2, "reputationChange": -1 }
            ])
        );
    }
}
