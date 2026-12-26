//! Auctioning the Heroes variant (`#475`) state machine and bid bounds.
//!
//! Runs during `GamePhase::Setup` before Round 1 `TacticsSelection`. Once all
//! seated players win a Hero, transitions to `GamePhase::Round` with
//! `tactics_selection_order` strictly reversed from `selection_order`
//! (ignoring negative Fame incurred during the auction).

use mk_types::client_state::{ClientHeroAuctionAssignment, ClientHeroAuctionState};
use mk_types::enums::{DummyTacticOrder, GamePhase, Hero, RoundPhase};
use mk_types::events::GameEvent;
use mk_types::ids::PlayerId;
use mk_types::legal_action::LegalAction;
use mk_types::state::{GameState, HeroAuctionState, HeroAuctionSubPhase};

use crate::action_pipeline::{ApplyError, ApplyResult};

/// Maximum legal bid during Auctioning the Heroes (last space on the 120-space Fame track).
pub const MAX_AUCTION_BID: u32 = 119;
/// Maximum increment above `highest_bid` enumerated in a single `BidHeroAuction` step.
pub const MAX_AUCTION_RAISE_WINDOW: u32 = 15;

/// Compute `(min_bid, max_bid, can_match)` for `player_id` if they are the active responder.
///
/// Returns `None` during `Picking` or when `player_id` is not the active actor.
/// When `min_bid > MAX_AUCTION_BID`, the caller should treat bidding as unavailable
/// (only `PassHeroAuction` is legal).
pub fn auction_bid_bounds(
    auction: &HeroAuctionState,
    player_id: &PlayerId,
) -> Option<(u32, u32, bool)> {
    if auction.current_actor_id() != Some(player_id) {
        return None;
    }
    let (min_bid, can_match) = match auction.sub_phase {
        HeroAuctionSubPhase::Picking => return None,
        HeroAuctionSubPhase::ChallengeCheck => (1, false),
        HeroAuctionSubPhase::Bidding => {
            let actor_rank = auction
                .selection_order
                .iter()
                .position(|id| id == player_id)?;
            let winner_rank = auction
                .selection_order
                .iter()
                .position(|id| Some(id) == auction.highest_bidder.as_ref())?;
            if actor_rank < winner_rank {
                (auction.highest_bid, true)
            } else {
                (auction.highest_bid.saturating_add(1), false)
            }
        }
    };
    let max_bid = auction
        .highest_bid
        .saturating_add(MAX_AUCTION_RAISE_WINDOW)
        .min(MAX_AUCTION_BID);
    Some((min_bid, max_bid, can_match))
}

/// Build the public client projection for `GameState::hero_auction`.
pub fn to_client_hero_auction_state(auction: &HeroAuctionState) -> ClientHeroAuctionState {
    let current_actor_id = auction.current_actor_id().cloned();
    let (min_bid, can_match) = current_actor_id
        .as_ref()
        .and_then(|actor_id| auction_bid_bounds(auction, actor_id))
        .filter(|(min, max, _)| min <= max)
        .map(|(min, _, can_match)| (Some(min), can_match))
        .unwrap_or((None, false));

    let assignments = auction
        .selection_order
        .iter()
        .filter_map(|player_id| {
            let &hero = auction.assigned_heroes.get(player_id)?;
            let fame_paid = auction.bids_paid.get(player_id).copied().unwrap_or(0);
            Some(ClientHeroAuctionAssignment {
                player_id: player_id.clone(),
                hero,
                fame_paid,
            })
        })
        .collect();

    ClientHeroAuctionState {
        selection_order: auction.selection_order.clone(),
        available_heroes: auction.available_heroes.clone(),
        assignments,
        sub_phase: auction.sub_phase,
        picker_id: auction.picker_id.clone(),
        nominated_hero: auction.nominated_hero,
        highest_bidder: auction.highest_bidder.clone(),
        highest_bid: auction.highest_bid,
        current_actor_id,
        min_bid,
        can_match,
    }
}

/// Enumerate legal Hero Auction actions for `player_idx` during `GamePhase::Setup`.
pub fn enumerate_auction_actions(
    state: &GameState,
    player_idx: usize,
    actions: &mut Vec<LegalAction>,
) {
    if state.phase != GamePhase::Setup || state.game_ended {
        return;
    }
    let Some(auction) = state.hero_auction.as_ref() else {
        return;
    };
    let Some(player) = state.players.get(player_idx) else {
        return;
    };
    if auction.current_actor_id() != Some(&player.id) {
        return;
    }

    match auction.sub_phase {
        HeroAuctionSubPhase::Picking => {
            for &hero in &auction.available_heroes {
                actions.push(LegalAction::PickAuctionHero { hero });
            }
        }
        HeroAuctionSubPhase::ChallengeCheck | HeroAuctionSubPhase::Bidding => {
            if let Some((min_bid, max_bid, _)) = auction_bid_bounds(auction, &player.id) {
                for fame in min_bid..=max_bid {
                    actions.push(LegalAction::BidHeroAuction { fame });
                }
            }
            actions.push(LegalAction::PassHeroAuction);
        }
    }
}

/// Return unpicked players in cyclic `selection_order` strictly after `anchor_id`.
fn cyclic_unpicked_after(
    auction: &HeroAuctionState,
    anchor_id: &PlayerId,
    exclude_folded: bool,
) -> Vec<PlayerId> {
    let n = auction.selection_order.len();
    let Some(start) = auction
        .selection_order
        .iter()
        .position(|id| id == anchor_id)
    else {
        return Vec::new();
    };
    (1..n)
        .filter_map(|offset| {
            let id = &auction.selection_order[(start + offset) % n];
            if auction.assigned_heroes.contains_key(id) {
                return None;
            }
            if exclude_folded && auction.folded.contains(id) {
                return None;
            }
            Some(id.clone())
        })
        .collect()
}

pub(crate) fn apply_pick_auction_hero(
    state: &mut GameState,
    player_idx: usize,
    hero: Hero,
) -> Result<ApplyResult, ApplyError> {
    if state.phase != GamePhase::Setup {
        return Err(ApplyError::InternalError(
            "PickAuctionHero: game is not in Setup phase".into(),
        ));
    }
    let player_id = state.players[player_idx].id.clone();
    let auction = state
        .hero_auction
        .as_ref()
        .ok_or_else(|| ApplyError::InternalError("PickAuctionHero: no active auction".into()))?;
    if auction.sub_phase != HeroAuctionSubPhase::Picking {
        return Err(ApplyError::InternalError(
            "PickAuctionHero: auction is not in Picking sub-phase".into(),
        ));
    }
    if auction.picker_id != player_id {
        return Err(ApplyError::InternalError(
            "PickAuctionHero: player is not the current picker".into(),
        ));
    }
    if !auction.available_heroes.contains(&hero) {
        return Err(ApplyError::InternalError(format!(
            "PickAuctionHero: hero {hero:?} is not available"
        )));
    }

    let others = cyclic_unpicked_after(auction, &player_id, false);
    let mut events = vec![GameEvent::HeroAuctionPicked {
        player_id: player_id.clone(),
        hero,
    }];

    if others.is_empty() {
        finalize_auction_winner(state, &player_id, hero, 0, &mut events)?;
    } else {
        let auction_mut = state.hero_auction.as_mut().expect("verified above");
        auction_mut.sub_phase = HeroAuctionSubPhase::ChallengeCheck;
        auction_mut.nominated_hero = Some(hero);
        auction_mut.highest_bidder = None;
        auction_mut.highest_bid = 0;
        auction_mut.folded.clear();
        auction_mut.awaiting_response = others;
    }

    Ok(ApplyResult {
        needs_reenumeration: true,
        game_ended: false,
        events,
    })
}

pub(crate) fn apply_bid_hero_auction(
    state: &mut GameState,
    player_idx: usize,
    fame: u32,
) -> Result<ApplyResult, ApplyError> {
    if state.phase != GamePhase::Setup {
        return Err(ApplyError::InternalError(
            "BidHeroAuction: game is not in Setup phase".into(),
        ));
    }
    let player_id = state.players[player_idx].id.clone();
    let auction = state
        .hero_auction
        .as_ref()
        .ok_or_else(|| ApplyError::InternalError("BidHeroAuction: no active auction".into()))?;
    if !matches!(
        auction.sub_phase,
        HeroAuctionSubPhase::ChallengeCheck | HeroAuctionSubPhase::Bidding
    ) {
        return Err(ApplyError::InternalError(
            "BidHeroAuction: auction is not accepting bids".into(),
        ));
    }
    if auction.current_actor_id() != Some(&player_id) {
        return Err(ApplyError::InternalError(
            "BidHeroAuction: player is not the active responder".into(),
        ));
    }
    let hero = auction
        .nominated_hero
        .ok_or_else(|| ApplyError::InternalError("BidHeroAuction: no nominated hero".into()))?;
    let (min_bid, max_bid, _) = auction_bid_bounds(auction, &player_id)
        .ok_or_else(|| ApplyError::InternalError("BidHeroAuction: invalid bid state".into()))?;
    if fame < min_bid || fame > max_bid {
        return Err(ApplyError::InternalError(format!(
            "BidHeroAuction: bid {fame} outside legal range {min_bid}..={max_bid}"
        )));
    }

    let next_awaiting = match auction.sub_phase {
        HeroAuctionSubPhase::ChallengeCheck => {
            // Original picker gets first chance to match or give up, followed by
            // all other unpicked players cyclically after the picker (excluding bidder).
            let mut order = Vec::new();
            order.push(auction.picker_id.clone());
            for id in cyclic_unpicked_after(auction, &auction.picker_id, false) {
                if id != player_id {
                    order.push(id);
                }
            }
            order
        }
        HeroAuctionSubPhase::Bidding => cyclic_unpicked_after(auction, &player_id, true),
        HeroAuctionSubPhase::Picking => unreachable!("validated above"),
    };

    let auction_mut = state.hero_auction.as_mut().expect("verified above");
    if auction_mut.sub_phase == HeroAuctionSubPhase::ChallengeCheck {
        auction_mut.folded.clear();
    }
    auction_mut.sub_phase = HeroAuctionSubPhase::Bidding;
    auction_mut.highest_bidder = Some(player_id.clone());
    auction_mut.highest_bid = fame;
    auction_mut.awaiting_response = next_awaiting;

    Ok(ApplyResult {
        needs_reenumeration: true,
        game_ended: false,
        events: vec![GameEvent::HeroAuctionBid {
            player_id,
            hero,
            fame,
        }],
    })
}

pub(crate) fn apply_pass_hero_auction(
    state: &mut GameState,
    player_idx: usize,
) -> Result<ApplyResult, ApplyError> {
    if state.phase != GamePhase::Setup {
        return Err(ApplyError::InternalError(
            "PassHeroAuction: game is not in Setup phase".into(),
        ));
    }
    let player_id = state.players[player_idx].id.clone();
    let (sub_phase, hero, winner_if_done) = {
        let auction = state.hero_auction.as_ref().ok_or_else(|| {
            ApplyError::InternalError("PassHeroAuction: no active auction".into())
        })?;
        if !matches!(
            auction.sub_phase,
            HeroAuctionSubPhase::ChallengeCheck | HeroAuctionSubPhase::Bidding
        ) {
            return Err(ApplyError::InternalError(
                "PassHeroAuction: auction is not awaiting responses".into(),
            ));
        }
        if auction.current_actor_id() != Some(&player_id) {
            return Err(ApplyError::InternalError(
                "PassHeroAuction: player is not the active responder".into(),
            ));
        }
        let hero = auction
            .nominated_hero
            .ok_or_else(|| ApplyError::InternalError("PassHeroAuction: no nominated hero".into()))?;
        let will_be_empty = auction.awaiting_response.len() == 1;
        let winner = if will_be_empty {
            match auction.sub_phase {
                HeroAuctionSubPhase::ChallengeCheck => Some((auction.picker_id.clone(), 0)),
                HeroAuctionSubPhase::Bidding => {
                    let bidder = auction.highest_bidder.clone().ok_or_else(|| {
                        ApplyError::InternalError("PassHeroAuction: missing highest bidder".into())
                    })?;
                    Some((bidder, auction.highest_bid))
                }
                HeroAuctionSubPhase::Picking => None,
            }
        } else {
            None
        };
        (auction.sub_phase, hero, winner)
    };

    let mut events = vec![GameEvent::HeroAuctionPassed {
        player_id: player_id.clone(),
        hero,
    }];

    {
        let auction_mut = state.hero_auction.as_mut().expect("verified above");
        auction_mut.awaiting_response.remove(0);
        if sub_phase == HeroAuctionSubPhase::Bidding && !auction_mut.folded.contains(&player_id) {
            auction_mut.folded.push(player_id);
        }
    }

    if let Some((winner_id, fame_paid)) = winner_if_done {
        finalize_auction_winner(state, &winner_id, hero, fame_paid, &mut events)?;
    }

    Ok(ApplyResult {
        needs_reenumeration: true,
        game_ended: false,
        events,
    })
}

fn finalize_auction_winner(
    state: &mut GameState,
    winner_id: &PlayerId,
    hero: Hero,
    fame_paid: u32,
    events: &mut Vec<GameEvent>,
) -> Result<(), ApplyError> {
    let winner_idx = state
        .players
        .iter()
        .position(|p| &p.id == winner_id)
        .ok_or_else(|| ApplyError::InternalError("Auction winner not found in players".into()))?;

    let initial_fame_cap = crate::fame::fame_cap(state);
    crate::setup::assign_hero_to_player(
        &mut state.players[winner_idx],
        hero,
        &state.scenario_config,
        initial_fame_cap,
        &mut state.rng,
    );
    state.players[winner_idx].fame -= fame_paid as i32;

    events.push(GameEvent::HeroAuctionWon {
        player_id: winner_id.clone(),
        hero,
        fame_paid,
    });

    let all_assigned_and_order = {
        let auction = state
            .hero_auction
            .as_mut()
            .ok_or_else(|| ApplyError::InternalError("finalize_auction_winner: no auction".into()))?;
        auction.assigned_heroes.insert(winner_id.clone(), hero);
        auction.bids_paid.insert(winner_id.clone(), fame_paid);
        auction.available_heroes.retain(|&h| h != hero);

        if auction.assigned_heroes.len() == auction.selection_order.len() {
            Some(auction.selection_order.clone())
        } else {
            let next_picker = auction
                .selection_order
                .iter()
                .find(|id| !auction.assigned_heroes.contains_key(*id))
                .cloned()
                .ok_or_else(|| {
                    ApplyError::InternalError("finalize_auction_winner: no remaining picker".into())
                })?;
            auction.picker_id = next_picker;
            auction.sub_phase = HeroAuctionSubPhase::Picking;
            auction.nominated_hero = None;
            auction.highest_bidder = None;
            auction.highest_bid = 0;
            auction.folded.clear();
            auction.awaiting_response.clear();
            None
        }
    };

    if let Some(selection_order) = all_assigned_and_order {
        let deferred_place_initial_tiles = state
            .hero_auction
            .take()
            .is_some_and(|auction| auction.place_initial_tiles_on_finish);
        state.phase = GamePhase::Round;
        state.round_phase = RoundPhase::TacticsSelection;
        // Rulebook: Round 1 Tactics are selected strictly in reverse Hero selection order,
        // ignoring negative Fame lost during the auction.
        state.tactics_selection_order = selection_order.iter().rev().cloned().collect();
        state.current_tactic_selector = state.tactics_selection_order.first().cloned();

        let used_heroes: Vec<Hero> = state.players.iter().map(|p| p.hero).collect();
        let has_unused_dummy_hero =
            mk_data::heroes::available_heroes(&state.scenario_config.enabled_expansions)
                .iter()
                .any(|h| !used_heroes.contains(h));
        if mk_data::scenarios::is_cooperative_scenario(&state.scenario_config)
            && state.scenario_config.dummy_tactic_order != DummyTacticOrder::None
            && has_unused_dummy_hero
        {
            let dummy_hero = crate::dummy_player::select_dummy_hero_for_expansions(
                &used_heroes,
                &state.scenario_config.enabled_expansions,
                &mut state.rng,
            );
            state.dummy_player = Some(crate::dummy_player::create_dummy_player_for_expansions(
                dummy_hero,
                &state.scenario_config.enabled_expansions,
                &mut state.rng,
            ));
            state
                .turn_order
                .push(PlayerId::from(crate::dummy_player::DUMMY_PLAYER_ID));
            if state.scenario_config.dummy_tactic_order == DummyTacticOrder::BeforeHumans {
                state.dummy_player_tactic = state
                    .rng
                    .random_index(state.available_tactics.len())
                    .map(|idx| state.available_tactics.remove(idx));
            }
        }

        crate::setup::init_volkare_return_setup(state);
        crate::setup::init_volkare_quest_setup(state);
        if state.scenario_config.draft_at_start {
            crate::draft_at_start::init_initial_aa_draft(state);
        }
        if deferred_place_initial_tiles {
            crate::setup::place_initial_tiles(state);
        }
        if !state.scenario_config.draft_at_start
            && crate::dungeon_lords::secret_site_pending_player_idx(state).is_none()
        {
            crate::end_turn::promote_level_up_reward(&mut state.players[0]);
        }

        if let Some(first_selector) = state.current_tactic_selector.clone() {
            events.push(GameEvent::TurnStarted {
                player_id: first_selector,
                round: 1,
                time_of_day: state.time_of_day,
            });
        }
    }

    Ok(())
}
