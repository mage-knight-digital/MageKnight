//! State filtering — convert `GameState` to `ClientGameState`.
//!
//! Hides private information (other players' hands, deck contents, unrevealed
//! enemies/tiles) and hydrates combat enemy definitions from `mk-data`.

use mk_data::enemies::get_enemy;
use mk_types::client_state::*;
use mk_types::enums::*;
use mk_types::ids::{CardId, PlayerId, SkillId, TacticId};
use mk_types::pending::{ActivePending, TomeOfAllSpellsPhase};

pub const PENDING_PHASE_SELECT_CARD: &str = "select_card";
pub const PENDING_PHASE_SELECT_SPELL: &str = "select_spell";
use mk_types::state::*;

/// Convert full game state to a client-visible view for a specific player.
///
/// The `for_player_id` determines which player sees full hand cards vs counts.
pub fn to_client_state(state: &GameState, for_player_id: &PlayerId) -> ClientGameState {
    let current_player_id = resolve_current_player_id(state);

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

        map: to_client_map(&state.map),
        source: to_client_source(&state.source, &state.players),
        offers: to_client_offers(&state.offers),
        deck_counts: to_client_deck_counts(&state.decks),
        combat: state.combat.as_ref().map(|c| to_client_combat(c, state, &current_player_id)),

        wound_pile_count: state.wound_pile_count,
        scenario_end_triggered: state.scenario_end_triggered,
        game_ended: state.game_ended,
        total_rounds: state.scenario_config.total_rounds,
        dummy_player: state.dummy_player.as_ref().map(|d| to_client_dummy(d, &state.dummy_player_tactic)),
        pending_cooperative_assault: state
            .pending_cooperative_assault
            .as_ref()
            .and_then(|proposal| to_client_cooperative_assault(proposal, state)),
    }
}

fn to_client_cooperative_assault(
    proposal: &CooperativeAssaultProposal,
    state: &GameState,
) -> Option<ClientCooperativeAssaultProposal> {
    let initiator_id = state.players.get(proposal.proposer_idx)?.id.clone();
    let city_color = state
        .map
        .hexes
        .get(&proposal.hex_coord.key())
        .and_then(|hex| hex.site.as_ref())
        .and_then(|site| site.city_color);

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
    match state.round_phase {
        RoundPhase::TacticsSelection => state
            .current_tactic_selector
            .clone()
            .unwrap_or_else(|| PlayerId::from("")),
        RoundPhase::PlayerTurns => {
            if let Some(assignee) = crate::cooperative_assault::cooperative_damage_assignee(state) {
                return state.players[assignee].id.clone();
            }
            let idx = state.current_player_index as usize;
            state
                .turn_order
                .get(idx)
                .cloned()
                .unwrap_or_else(|| PlayerId::from(""))
        }
    }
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

    ClientPlayer {
        id: player.id.clone(),
        hero: player.hero,
        position: player.position,

        fame: player.fame,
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
            })
            .collect(),
        attached_banners: player.attached_banners.to_vec(),

        skills: player.skills.clone(),

        crystals: player.crystals,
        mana_tokens: player
            .pure_mana
            .iter()
            .map(|t| ClientManaToken { color: t.color })
            .collect(),
        kept_enemy_tokens: player.kept_enemy_tokens.to_vec(),

        move_points: player.move_points,
        influence_points: player.influence_points,
        healing_points: player.healing_points,

        combat_accumulator: ClientCombatAccumulator {
            attack: player.combat_accumulator.attack,
            block: player.combat_accumulator.block,
            block_elements: player.combat_accumulator.block_elements,
        },

        selected_tactic: player.selected_tactic.clone(),
        tactic_flipped: player.flags.contains(PlayerFlags::TACTIC_FLIPPED),
        stolen_mana_die: player.tactic_state.stored_mana_die.as_ref().map(|d| {
            ClientStolenDie {
                die_id: d.die_id.clone(),
                color: d.color,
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

        pending: player
            .pending
            .active
            .as_ref()
            .map(|active| to_client_pending(active, player, is_self, state)),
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
    let card_ids = pending_card_ids(active, player, is_self);
    let skill_ids = pending_skill_ids(active, is_self);
    let phase = pending_phase(active, is_self);
    ClientPendingInfo {
        kind,
        label,
        options,
        selected,
        level_up_data,
        card_ids,
        skill_ids,
        phase,
    }
}

/// Expose card IDs for pendings that require the client to show a card selection UI.
fn pending_card_ids(active: &ActivePending, player: &PlayerState, is_self: bool) -> Vec<CardId> {
    match active {
        ActivePending::Meditation(med) => match med.phase {
            mk_types::pending::MeditationPhase::SelectCards => player.discard.clone(),
            mk_types::pending::MeditationPhase::PlaceCards if is_self => {
                med.selected_card_ids.clone()
            }
            mk_types::pending::MeditationPhase::PlaceCards => Vec::new(),
        },
        ActivePending::CardEndTurnEffect(pending)
            if matches!(pending.effect, mk_types::effect::CardEndTurnEffect::OfferDiscardReclaim { .. }) =>
        {
            player.discard.clone()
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
        ActivePending::BannerProtectionChoice => "banner_protection",
        ActivePending::SourceOpeningReroll { .. } => "source_opening_reroll",
        ActivePending::Meditation(_) => "meditation",
        ActivePending::PlunderDecision => "plunder_decision",
        ActivePending::UnitMaintenance(_) => "unit_maintenance",
        ActivePending::TerrainCostReduction(_) => "terrain_cost_reduction",
        ActivePending::CardEndTurnEffect(pending) => match pending.effect {
            mk_types::effect::CardEndTurnEffect::OfferDiscardReclaim { .. } => "crystal_joy_reclaim",
            mk_types::effect::CardEndTurnEffect::OfferDeckPlacement { .. } => "card_end_turn_effect",
        },
        ActivePending::UnitAbilityChoice { .. } => "unit_ability_choice",
        ActivePending::SubsetSelection(ss) => match &ss.kind {
            mk_types::pending::SubsetSelectionKind::Rethink => "rethink",
            mk_types::pending::SubsetSelectionKind::MidnightMeditation => "midnight_meditation",
            mk_types::pending::SubsetSelectionKind::ManaSearch { .. } => "mana_search",
            mk_types::pending::SubsetSelectionKind::AttackTargets { .. } => "attack_targets",
            mk_types::pending::SubsetSelectionKind::RestWoundDiscard { .. } => "rest_wound_discard",
        },
        ActivePending::SelectCombatEnemy { .. } => "select_combat_enemy",
        ActivePending::SiteRewardChoice { .. } => "site_reward_choice",
        ActivePending::TomeOfAllSpells(_) => "tome_of_all_spells",
        ActivePending::CircletOfProficiency(_) => "circlet_of_proficiency",
        ActivePending::ArtifactSelection(_) => "artifact_selection",
        ActivePending::CrystalRollColorChoice { .. } => "crystal_roll_color",
    }
}

// =============================================================================
// Map filtering
// =============================================================================

fn to_client_map(map: &MapState) -> ClientMapState {
    ClientMapState {
        hexes: map
            .hexes
            .values()
            .map(|hex| {
                let key = format!("{},{}", hex.coord.q, hex.coord.r);
                let value = ClientHexState {
                    coord: hex.coord,
                    terrain: hex.terrain,
                    tile_id: hex.tile_id,
                    site: hex.site.as_ref().map(|s| ClientSite {
                        site_type: s.site_type,
                        owner: s.owner.clone(),
                        is_conquered: s.is_conquered,
                        is_burned: s.is_burned,
                        city_color: s.city_color,
                        mine_color: s.mine_color,
                    }),
                    rampaging_enemies: hex.rampaging_enemies.to_vec(),
                    enemies: hex
                        .enemies
                        .iter()
                        .map(|e| ClientHexEnemy {
                            color: e.color,
                            is_revealed: e.is_revealed,
                            token_id: if e.is_revealed {
                                Some(e.token_id.clone())
                            } else {
                                None
                            },
                        })
                        .collect(),
                    shield_tokens: hex.shield_tokens.clone(),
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
    }
}

fn to_client_deck_counts(decks: &GameDecks) -> ClientDeckCounts {
    ClientDeckCounts {
        spells: decks.spell_deck.len(),
        advanced_actions: decks.advanced_action_deck.len(),
        artifacts: decks.artifact_deck.len(),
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
) -> ClientCombatState {
    let declared_attack_armor_needed =
        combat.declared_attack_targets.as_ref().and_then(|targets| {
            let attack_type = combat.declared_attack_type?;
            let player = state
                .players
                .iter()
                .find(|player| player.id == *current_player_id)?;
            crate::combat_resolution::evaluate_attack(state, player, targets, attack_type)
                .map(|evaluation| evaluation.result.total_armor)
        });

    ClientCombatState {
        phase: combat.phase,
        enemies: combat
            .enemies
            .iter()
            .filter(|e| !e.is_summoner_hidden)
            .map(hydrate_combat_enemy)
            .collect(),
        wounds_this_combat: combat.wounds_this_combat,
        fame_gained: combat.fame_gained,
        is_at_fortified_site: combat.is_at_fortified_site,
        declared_attack_targets: combat.declared_attack_targets.clone(),
        declared_attack_type: combat.declared_attack_type,
        declared_attack_armor_needed,
    }
}

fn hydrate_combat_enemy(enemy: &CombatEnemy) -> ClientCombatEnemy {
    let def = get_enemy(enemy.enemy_id.as_str());

    ClientCombatEnemy {
        instance_id: enemy.instance_id.clone(),
        enemy_id: enemy.enemy_id.clone(),

        name: def.map(|d| d.name.to_string()).unwrap_or_else(|| "???".into()),
        color: def.map(|d| d.color).unwrap_or(EnemyColor::Brown),
        attack: def.map(|d| d.attack).unwrap_or(0),
        attack_element: def.map(|d| d.attack_element).unwrap_or(Element::Physical),
        armor: def.map(|d| d.armor).unwrap_or(0),
        fame: def.map(|d| d.fame).unwrap_or(0),
        resistances: def
            .map(|d| d.resistances.to_vec())
            .unwrap_or_default(),
        abilities: def.map(|d| d.abilities.to_vec()).unwrap_or_default(),
        attacks: def.and_then(|d| {
            d.attacks.map(|atks| {
                atks.iter()
                    .map(|a| ClientEnemyAttack {
                        damage: a.damage,
                        element: a.element,
                        ability: a.ability,
                    })
                    .collect()
            })
        }),

        is_blocked: enemy.is_blocked,
        is_defeated: enemy.is_defeated,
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

// =============================================================================
// Tests
// =============================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use mk_data::cards::{
        CARD_BANNER_OF_COMMAND, CARD_BOOK_OF_WISDOM, CARD_FIREBALL, CARD_FLAME_WALL,
        CARD_IMPROVISATION, CARD_MARCH, CARD_RAGE, CARD_SWIFTNESS, CARD_TRAINING, CARD_WOUND,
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

        let json = serde_json::to_string(&client).expect("should serialize to JSON");
        assert!(!json.is_empty());
        // Round-trip
        let _: ClientGameState =
            serde_json::from_str(&json).expect("should deserialize from JSON");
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
}
