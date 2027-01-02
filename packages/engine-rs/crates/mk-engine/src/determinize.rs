//! Memoryless hidden-information determinization for tree search.
//!
//! [`determinize_state`] clones a [`GameState`] and resamples every component hidden
//! from `observer_idx` while preserving exact client-visible state (`to_client_state`),
//! legal actions, component conservation, and forward rollout playability.

use std::collections::{BTreeMap, BTreeSet};

use mk_data::cards::CARD_WOUND;
use mk_data::enemies::get_enemy;
use mk_data::enemy_piles::{enemy_id_from_token, SUBSTITUTE_BROWN_TOKEN_ID};
use mk_data::pile_helpers::TokenPileStore;
use mk_data::tiles::is_city_tile;
use mk_types::enums::{
    EnemyColor, Faction, GamePhase, ManaColor, RoundPhase, TileId, VolkareCampTileMode,
    ALL_ENEMY_COLORS,
};
use mk_types::ids::{CardId, EnemyTokenId, PlayerId, RuinsTokenId};
use mk_types::modifier::ModifierEffect;
use mk_types::pending::{
    ActivePending, BookOfWisdomPhase, ChoiceResolution, DeferredPending, PeacefulMomentOption,
    PendingTacticDecision, SubsetSelectionKind, TomeOfAllSpellsPhase,
};
use mk_types::rng::RngState;
use mk_types::state::{
    FactionEnemyPiles, GameState, InteractiveCombatRevealStatus, PlayerFlags, PlayerState,
    VolkareCoopPhase,
};

/// Sort before Fisher-Yates shuffling so `determinize_state` is pointwise
/// (seed-for-seed) invariant to the input permutation of hidden zones, not
/// merely distributionally invariant.
fn canonical_shuffle<T: Ord>(slice: &mut [T], rng: &mut RngState) {
    slice.sort();
    rng.shuffle(slice);
}

/// Resample all information hidden from `observer_idx` using `rng`.
///
/// # Panics
///
/// Panics if `observer_idx >= state.players.len()`.
pub fn determinize_state(
    state: &GameState,
    observer_idx: usize,
    rng: &mut RngState,
) -> GameState {
    assert!(
        observer_idx < state.players.len(),
        "determinize_state: observer_idx {observer_idx} out of bounds for {} players",
        state.players.len()
    );

    let mut det = state.clone();
    let observer_id = det.players[observer_idx].id.clone();

    // 1. Fresh RNG so search never sees true future dice/draws.
    det.rng = RngState::new(rng.next_u32());

    // 2. Observer hidden zones: deck + face-down Sparing Power stash + unowned hero skills.
    determinize_observer(&mut det, observer_idx, rng);

    // 3. Opponent hidden zones: hand + deck + sparing power (guarded by hand-constrained pendings).
    determinize_opponents(&mut det, observer_idx, rng);

    // 4. Shared card & faction-token decks + opponent draft_at_start AA pools.
    determinize_shared_decks(&mut det, observer_idx, rng);

    // 5. Map tile deck (preserving scenario city/Volkare-camp layering).
    determinize_tile_deck(&mut det, rng);

    // 6. Unified unrevealed enemy token resampling across map, Volkare army, ghostly attacks, and draw piles.
    determinize_enemy_tokens(&mut det, &observer_id, rng);

    // 7. Unrevealed Ruins tokens + ruins draw pile.
    determinize_ruins_tokens(&mut det, rng);

    // 8. Dummy player deck + recomputed remaining turn schedule.
    determinize_dummy_player(&mut det, rng);

    // 9. General Volkare hidden deed deck & extra hero skills.
    determinize_volkare(&mut det, rng);

    // 10. Interactive Combat hidden spare mana die (when observer is not the overseer).
    determinize_interactive_combat(&mut det, &observer_id, rng);

    det
}

fn determinize_observer(det: &mut GameState, observer_idx: usize, rng: &mut RngState) {
    let observer = &mut det.players[observer_idx];
    shuffle_deck_and_sparing_power(
        &mut observer.deck,
        &mut observer.tactic_state.sparing_power_stored,
        rng,
    );
    // Active LevelUpReward drawn_skills are visible to the observer, while unpromoted
    // deferred LevelUpRewards are unseen and pool back with remaining_hero_skills.
    shuffle_player_hidden_skills(observer, false, rng);
}

fn shuffle_player_hidden_skills(
    player: &mut PlayerState,
    include_active_level_up: bool,
    rng: &mut RngState,
) {
    let active_len = if include_active_level_up {
        match &player.pending.active {
            Some(ActivePending::LevelUpReward(r)) if !r.drawn_skills.is_empty() => {
                Some(r.drawn_skills.len())
            }
            _ => None,
        }
    } else {
        None
    };

    let mut deferred_slots: Vec<(usize, usize, usize)> = Vec::new();
    for (def_idx, deferred) in player.pending.deferred.iter().enumerate() {
        if let DeferredPending::LevelUpRewards(rewards) = deferred {
            for (rew_idx, reward) in rewards.iter().enumerate() {
                if !reward.drawn_skills.is_empty() {
                    deferred_slots.push((def_idx, rew_idx, reward.drawn_skills.len()));
                }
            }
        }
    }

    if active_len.is_none() && deferred_slots.is_empty() {
        canonical_shuffle(&mut player.remaining_hero_skills, rng);
        return;
    }

    let extra: usize = active_len.unwrap_or(0)
        + deferred_slots.iter().map(|&(_, _, len)| len).sum::<usize>();
    let mut pool = Vec::with_capacity(player.remaining_hero_skills.len() + extra);
    pool.append(&mut player.remaining_hero_skills);

    if active_len.is_some() {
        if let Some(ActivePending::LevelUpReward(ref mut r)) = player.pending.active {
            pool.extend(r.drawn_skills.drain(..));
        }
    }
    for &(def_idx, rew_idx, _) in &deferred_slots {
        if let DeferredPending::LevelUpRewards(ref mut rewards) = player.pending.deferred[def_idx] {
            pool.extend(rewards[rew_idx].drawn_skills.drain(..));
        }
    }

    canonical_shuffle(&mut pool, rng);
    let mut iter = pool.into_iter();
    if let Some(len) = active_len {
        if let Some(ActivePending::LevelUpReward(ref mut r)) = player.pending.active {
            r.drawn_skills.extend(iter.by_ref().take(len));
        }
    }
    for (def_idx, rew_idx, len) in deferred_slots {
        if let DeferredPending::LevelUpRewards(ref mut rewards) = player.pending.deferred[def_idx] {
            rewards[rew_idx].drawn_skills.extend(iter.by_ref().take(len));
        }
    }
    player.remaining_hero_skills = iter.collect();
}

fn shuffle_deck_and_sparing_power(
    deck: &mut Vec<CardId>,
    sparing_power_stored: &mut Vec<CardId>,
    rng: &mut RngState,
) {
    if sparing_power_stored.is_empty() {
        canonical_shuffle(deck, rng);
        return;
    }
    let deck_len = deck.len();
    let mut pool = Vec::with_capacity(deck_len + sparing_power_stored.len());
    pool.append(deck);
    pool.append(sparing_power_stored);
    canonical_shuffle(&mut pool, rng);
    *sparing_power_stored = pool.split_off(deck_len);
    *deck = pool;
}

fn determinize_opponents(det: &mut GameState, observer_idx: usize, rng: &mut RngState) {
    let coop_constrained = coop_suitability_constrained_opponents(det, observer_idx);
    for (j, &preserve_non_wound) in coop_constrained.iter().enumerate() {
        if j == observer_idx {
            continue;
        }

        let ghostly_stashed_hand_constrained = det
            .pending_ghostly_attack
            .as_ref()
            .filter(|pga| pga.target_player_idx == j)
            .and_then(|pga| pga.stashed_turn_start_pending.as_ref())
            .is_some_and(is_hand_constrained_pending);

        let opponent = &mut det.players[j];
        // WHY: Immediate-spend mana tokens (e.g., Arythea's Invocation, or Polarization
        // targeting an Immediate token) were pre-validated against the opponent's exact hand;
        // shuffling the consuming card(s) into deck leaves `retain_immediate_spend_actions`
        // with zero legal actions on the next rollout step.
        let keep_hand_fixed = has_hand_constrained_pending(opponent)
            || ghostly_stashed_hand_constrained
            || opponent.has_immediate_spend_mana();

        if keep_hand_fixed {
            shuffle_deck_and_sparing_power(
                &mut opponent.deck,
                &mut opponent.tactic_state.sparing_power_stored,
                rng,
            );
        } else if preserve_non_wound {
            shuffle_hand_deck_and_sparing_power_preserving_non_wound(
                &mut opponent.hand,
                &mut opponent.deck,
                &mut opponent.tactic_state.sparing_power_stored,
                rng,
            );
        } else {
            shuffle_hand_deck_and_sparing_power(
                &mut opponent.hand,
                &mut opponent.deck,
                &mut opponent.tactic_state.sparing_power_stored,
                rng,
            );
        }

        // Sync any deferred or stashed Preparation deck snapshot to the newly shuffled deck.
        if let Some(ref mut active) = opponent.pending.active {
            sync_preparation_snapshot(active, &opponent.deck);
        }
        if let Some(ref mut stashed) = opponent.pending.stashed_turn_start_pending {
            sync_preparation_snapshot(stashed, &opponent.deck);
        }
        shuffle_player_hidden_skills(opponent, true, rng);

        let updated_deck = opponent.deck.clone();
        if let Some(ref mut pga) = det.pending_ghostly_attack {
            if pga.target_player_idx == j {
                if let Some(ref mut stashed) = pga.stashed_turn_start_pending {
                    sync_preparation_snapshot(stashed, &updated_deck);
                }
            }
        }
    }
}

fn sync_preparation_snapshot(pending: &mut ActivePending, deck: &[CardId]) {
    if let ActivePending::TacticDecision(PendingTacticDecision::Preparation { deck_snapshot }) =
        pending
    {
        *deck_snapshot = deck.to_vec();
    }
}

fn has_hand_constrained_pending(player: &PlayerState) -> bool {
    player
        .pending
        .active
        .as_ref()
        .is_some_and(is_hand_constrained_pending)
        || player
            .pending
            .stashed_turn_start_pending
            .as_deref()
            .is_some_and(is_hand_constrained_pending)
}

/// Exhaustive classifier for pendings that reference hand indices or require specific
/// cards to remain in `player.hand` on the next step.
///
/// WHY: Exhaustive matches (no wildcards) ensure any newly added `ActivePending`,
/// `ChoiceResolution`, or `SubsetSelectionKind` variant must be classified explicitly
/// at compile time instead of silently corrupting opponent rollouts.
fn is_hand_constrained_pending(pending: &ActivePending) -> bool {
    match pending {
        ActivePending::Choice(choice) => is_hand_constrained_choice(&choice.resolution),
        ActivePending::DiscardForBonus(_)
        | ActivePending::Decompose(_)
        | ActivePending::MaximalEffect(_)
        | ActivePending::GladeWoundChoice
        | ActivePending::BannerProtectionChoice => true,
        ActivePending::BookOfWisdom(bow) => bow.phase == BookOfWisdomPhase::SelectCard,
        ActivePending::Training(t) => t.phase == BookOfWisdomPhase::SelectCard,
        ActivePending::TomeOfAllSpells(tome) => tome.phase == TomeOfAllSpellsPhase::SelectCard,
        ActivePending::SubsetSelection(ss) => match &ss.kind {
            SubsetSelectionKind::RestWoundDiscard { .. }
            | SubsetSelectionKind::DiscardCardsForAttack { .. } => true,
            SubsetSelectionKind::Rethink | SubsetSelectionKind::MidnightMeditation => {
                !ss.selected.is_empty()
            }
            SubsetSelectionKind::ManaSearch { .. }
            | SubsetSelectionKind::AttackTargets { .. } => false,
        },
        ActivePending::TacticDecision(_)
        | ActivePending::LevelUpReward(_)
        | ActivePending::DeepMineChoice { .. }
        | ActivePending::PityWoundChoice
        | ActivePending::SourceOpeningDieChoice { .. }
        | ActivePending::SourceOpeningReroll { .. }
        | ActivePending::Meditation(_)
        | ActivePending::VolkareAttack(_)
        | ActivePending::GhostlyAttack(_)
        | ActivePending::PlunderDecision
        | ActivePending::UnitMaintenance(_)
        | ActivePending::TerrainCostReduction(_)
        | ActivePending::CardEndTurnEffect(_)
        | ActivePending::UnitAbilityChoice { .. }
        | ActivePending::SiteRewardChoice { .. }
        | ActivePending::CircletOfProficiency(_)
        | ActivePending::ArtifactSelection(_)
        | ActivePending::SelectCombatEnemy { .. }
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
        | ActivePending::DraftedAaDeckInsert => false,
    }
}

fn is_hand_constrained_choice(resolution: &ChoiceResolution) -> bool {
    match resolution {
        ChoiceResolution::DiscardThenContinue { .. }
        | ChoiceResolution::BoostTarget { .. }
        | ChoiceResolution::InvocationDiscard { .. }
        | ChoiceResolution::ShapeshiftCardSelect { .. }
        | ChoiceResolution::ShapeshiftTypeSelect { .. }
        | ChoiceResolution::RitualOfPainDiscard { .. }
        | ChoiceResolution::DiscardForCrystalSelect { .. }
        | ChoiceResolution::MagicTalentDiscardSelect { .. }
        | ChoiceResolution::MindReadRivalDiscard { .. }
        | ChoiceResolution::RegenerateMana { .. } => true,
        ChoiceResolution::PeacefulMomentConversion { option_map, .. } => option_map
            .iter()
            .any(|opt| matches!(opt, PeacefulMomentOption::HealWound)),
        ChoiceResolution::Standard
        | ChoiceResolution::BorrowedSkill
        | ChoiceResolution::CrystallizeConsume
        | ChoiceResolution::ManaDrawDieSelect { .. }
        | ChoiceResolution::ManaDrawTakeDie { .. }
        | ChoiceResolution::ReadyUnitTarget { .. }
        | ChoiceResolution::HealUnitTarget { .. }
        | ChoiceResolution::PureMagicConsume { .. }
        | ChoiceResolution::UniversalPowerMana { .. }
        | ChoiceResolution::SecretWaysLake
        | ChoiceResolution::FlightDestination { .. }
        | ChoiceResolution::DuelingTarget { .. }
        | ChoiceResolution::PolarizationConvert { .. }
        | ChoiceResolution::CurseTarget { .. }
        | ChoiceResolution::CurseMode { .. }
        | ChoiceResolution::EnemyAttackIndex { .. }
        | ChoiceResolution::ForkedLightningTarget { .. }
        | ChoiceResolution::KnowYourPreyTarget { .. }
        | ChoiceResolution::KnowYourPreyOption { .. }
        | ChoiceResolution::PuppetMasterMode
        | ChoiceResolution::PuppetMasterKeepSelect { .. }
        | ChoiceResolution::PuppetMasterSelectToken { .. }
        | ChoiceResolution::PuppetMasterUseMode { .. }
        | ChoiceResolution::NaturesVengeanceTarget { .. }
        | ChoiceResolution::WolfsHowlArmorTarget { .. }
        | ChoiceResolution::WolfsHowlAttackTarget { .. }
        | ChoiceResolution::ManaOverloadColorSelect
        | ChoiceResolution::ManaOverloadBonusSelect { .. }
        | ChoiceResolution::SourceOpeningDieSelect { .. }
        | ChoiceResolution::MasterOfChaosGoldChoice
        | ChoiceResolution::EnergyFlowTarget { .. }
        | ChoiceResolution::EnergyFlowSpendRivalUnit { .. }
        | ChoiceResolution::ManaBoltTokenSelect { .. }
        | ChoiceResolution::SacrificePairSelect { .. }
        | ChoiceResolution::ManaClaimDieSelect { .. }
        | ChoiceResolution::ManaClaimModeSelect { .. }
        | ChoiceResolution::ManaSourceSelect { .. }
        | ChoiceResolution::SongOfWindLake
        | ChoiceResolution::SelectUnitModifier { .. }
        | ChoiceResolution::PowerOfCrystalsGainColor { .. }
        | ChoiceResolution::CrystalMasteryGainColor { .. }
        | ChoiceResolution::ManaStormDieSelect { .. }
        | ChoiceResolution::SpellForgeCrystal { .. }
        | ChoiceResolution::BloodBasicManaSelect { .. }
        | ChoiceResolution::BloodBasicAaSelect { .. }
        | ChoiceResolution::BloodPoweredWoundSelect
        | ChoiceResolution::BloodPoweredAaSelect
        | ChoiceResolution::DodgeAndWeaveAttackTarget { .. }
        | ChoiceResolution::MagicTalentSpellSelect { .. }
        | ChoiceResolution::MagicTalentGainSelect { .. }
        | ChoiceResolution::ManaMeltdownGainCrystal { .. }
        | ChoiceResolution::ManaMeltdownColorSelect { .. }
        | ChoiceResolution::MindReadColorSelect { .. }
        | ChoiceResolution::MindStealSelect { .. }
        | ChoiceResolution::CallToArmsUnitSelect { .. }
        | ChoiceResolution::CallToArmsAbilitySelect { .. }
        | ChoiceResolution::FreeRecruitTarget { .. }
        | ChoiceResolution::FreeRecruitDisband { .. }
        | ChoiceResolution::BannerOfCommandAssign { .. }
        | ChoiceResolution::WingsOfNightTarget { .. }
        | ChoiceResolution::BannerOfFearTarget { .. }
        | ChoiceResolution::PossessEnemyTarget { .. }
        | ChoiceResolution::ReadyUnitsBudgetSelect { .. }
        | ChoiceResolution::ReadyUnitsForInfluenceSelect { .. }
        | ChoiceResolution::MysteriousBoxUse { .. }
        | ChoiceResolution::MysteriousBoxBannerTarget { .. }
        | ChoiceResolution::OrbOfTwilightColor { .. }
        | ChoiceResolution::MysticalMapSlot { .. }
        | ChoiceResolution::TomeOfRelearningGiveSkill { .. }
        | ChoiceResolution::TomeOfRelearningTakeSkill { .. }
        | ChoiceResolution::MazeUnitSelect { .. }
        | ChoiceResolution::PvpBlockEffectTarget { .. } => false,
    }
}

fn shuffle_hand_deck_and_sparing_power(
    hand: &mut Vec<CardId>,
    deck: &mut Vec<CardId>,
    sparing_power_stored: &mut Vec<CardId>,
    rng: &mut RngState,
) {
    let hand_len = hand.len();
    let deck_len = deck.len();
    let sparing_len = sparing_power_stored.len();
    let total = hand_len + deck_len + sparing_len;
    if total <= 1 {
        return;
    }
    let mut pool = Vec::with_capacity(total);
    pool.append(hand);
    pool.append(deck);
    pool.append(sparing_power_stored);
    canonical_shuffle(&mut pool, rng);

    let mut rest = pool.split_off(hand_len);
    *sparing_power_stored = rest.split_off(deck_len);
    *deck = rest;
    *hand = pool;
}

/// Opponents whose `hand` non-Wound suitability predicate currently affects
/// `observer_idx`'s enumerated `ProposeCooperativeAssault` or `ProposeVolkareCoop`
/// legal actions.
///
/// WHY: `cooperative_assault::find_eligible_invitees` (also used by `volkare_coop`)
/// filters adjacent unflipped allies by whether they hold at least one non-Wound card.
/// Conditioning only these opponents preserves exact observer legal-action invariance
/// without leaking hidden hand composition for unrelated opponents or phases.
fn coop_suitability_constrained_opponents(state: &GameState, observer_idx: usize) -> Vec<bool> {
    let mut constrained = vec![false; state.players.len()];

    if state.game_ended
        || state.phase != GamePhase::Round
        || state.round_phase != RoundPhase::PlayerTurns
        || crate::legal_actions::immediate_blocking_pending_player_idx(state).is_some()
        || state.pending_cooperative_assault.is_some()
        || state.pending_volkare_coop.as_ref().is_some_and(|c| {
            matches!(
                c.phase,
                VolkareCoopPhase::Proposing | VolkareCoopPhase::AwaitingResponses
            )
        })
        || state.combat.is_some()
        || state.pvp_combat.is_some()
        || !crate::legal_actions::is_active_player(state, observer_idx)
    {
        return constrained;
    }

    let observer = &state.players[observer_idx];
    if observer.pending.active.is_some()
        || crate::cooperative_assault::is_in_cooperative_pre_move(state, observer_idx)
        || crate::volkare_coop::is_in_pre_move(state, observer_idx)
        || crate::legal_actions::utils::must_forfeit_or_announce(state, observer)
        || crate::legal_actions::utils::all_wounds_blocks_turn(state, observer)
        || observer.maze_entry.is_some()
        || observer.has_immediate_spend_mana()
        || state.end_of_round_announced_by.is_some()
        || state.scenario_end_triggered
        || observer
            .flags
            .contains(PlayerFlags::HAS_TAKEN_ACTION_THIS_TURN)
        || observer
            .flags
            .contains(PlayerFlags::ROUND_ORDER_TOKEN_FLIPPED)
    {
        return constrained;
    }

    let Some(observer_pos) = observer.position else {
        return constrained;
    };
    if !crate::pvp::other_players_on_hex(state, observer_idx, observer_pos).is_empty() {
        return constrained;
    }

    let mut mark_adjacent_unflipped = |target_hex| {
        for (j, opp) in state.players.iter().enumerate() {
            if j == observer_idx
                || constrained[j]
                || opp.flags.contains(PlayerFlags::ROUND_ORDER_TOKEN_FLIPPED)
            {
                continue;
            }
            if let Some(pos) = opp.position {
                if crate::movement::is_adjacent_to_city_or_megapolis(state, pos, target_hex) {
                    constrained[j] = true;
                }
            }
        }
    };

    // Adjacent unconquered Cities and active Faction Leaders (`ProposeCooperativeAssault`).
    let mut visited_anchors = BTreeSet::new();
    for neighbor in observer_pos.neighbors() {
        let anchor = crate::movement::city_anchor_coord(state, neighbor);
        if !visited_anchors.insert((anchor.q, anchor.r)) {
            continue;
        }
        let Ok((target, garrison_size)) =
            crate::cooperative_assault::resolve_cooperative_target(state, anchor)
        else {
            continue;
        };
        let min_share =
            crate::cooperative_assault::distribution_min_share(target, 2, garrison_size);
        if garrison_size >= min_share.saturating_mul(2) {
            mark_adjacent_unflipped(anchor);
        }
    }

    // Adjacent active General Volkare (`ProposeVolkareCoop`).
    if state.pending_volkare_coop.is_none()
        && state.cooperative_assault.is_none()
        && state.pending_volkare_attack.is_none()
    {
        if let Some(volkare_coord) = state
            .volkare
            .as_ref()
            .and_then(|v| v.position)
            .filter(|&coord| crate::volkare::is_volkare_at(state, coord))
        {
            if crate::cooperative_assault::is_adjacent(observer_pos, volkare_coord) {
                if let Ok((elite_total, common_total)) =
                    crate::volkare_coop::volkare_army_group_totals(state)
                {
                    if elite_total.saturating_add(common_total) >= 2 {
                        mark_adjacent_unflipped(volkare_coord);
                    }
                }
            }
        }
    }

    constrained
}

/// Shuffle `hand`, `deck`, and `sparing_power_stored` while preserving the observable
/// `hand.iter().any(|c| c.as_str() != CARD_WOUND)` predicate under its exact conditional
/// uniform distribution and pointwise invariance to hidden input order.
fn shuffle_hand_deck_and_sparing_power_preserving_non_wound(
    hand: &mut Vec<CardId>,
    deck: &mut Vec<CardId>,
    sparing_power_stored: &mut Vec<CardId>,
    rng: &mut RngState,
) {
    let hand_len = hand.len();
    let deck_len = deck.len();
    let sparing_len = sparing_power_stored.len();
    let total = hand_len + deck_len + sparing_len;
    if total <= 1 {
        return;
    }

    let had_non_wound = hand.iter().any(|c| c.as_str() != CARD_WOUND);
    if !had_non_wound {
        // Every card currently in `hand` is `CARD_WOUND` (or `hand` is empty), and all
        // Wounds are indistinguishable, so keeping `hand` fixed and shuffling the remaining
        // `deck + sparing_power_stored` pool is the exact conditional distribution.
        shuffle_deck_and_sparing_power(deck, sparing_power_stored, rng);
        return;
    }

    let total_wounds = hand
        .iter()
        .chain(deck.iter())
        .chain(sparing_power_stored.iter())
        .filter(|c| c.as_str() == CARD_WOUND)
        .count();
    if total_wounds < hand_len {
        shuffle_hand_deck_and_sparing_power(hand, deck, sparing_power_stored, rng);
        return;
    }

    let mut non_wounds = Vec::with_capacity(total - total_wounds);
    let mut wounds = Vec::with_capacity(total_wounds);
    for card in hand
        .drain(..)
        .chain(deck.drain(..))
        .chain(sparing_power_stored.drain(..))
    {
        if card.as_str() == CARD_WOUND {
            wounds.push(card);
        } else {
            non_wounds.push(card);
        }
    }

    let non_wound_count = non_wounds.len();
    let wound_count = wounds.len();
    // Sample `hand_wounds` from the hypergeometric distribution conditioned on
    // `hand_wounds <= hand_len - 1` (at least one non-Wound in hand).
    let min_w = hand_len.saturating_sub(non_wound_count);
    let max_w = hand_len - 1;
    let hand_wounds = if min_w == max_w {
        min_w
    } else {
        let mut log_weights = Vec::with_capacity(max_w - min_w + 1);
        let mut acc = 0.0_f64;
        let mut max_log = 0.0_f64;
        log_weights.push(acc);
        for w in min_w..max_w {
            let num = ((wound_count - w) as f64) * ((hand_len - w) as f64);
            let den = ((w + 1) as f64) * ((non_wound_count + w + 1 - hand_len) as f64);
            acc += (num / den).ln();
            if acc > max_log {
                max_log = acc;
            }
            log_weights.push(acc);
        }
        let weights: Vec<f64> = log_weights
            .into_iter()
            .map(|lw| (lw - max_log).exp())
            .collect();
        let total_weight: f64 = weights.iter().sum();
        let mut draw = rng.next_f64() * total_weight;
        let mut chosen = max_w;
        for (offset, &weight) in weights.iter().enumerate() {
            if draw < weight {
                chosen = min_w + offset;
                break;
            }
            draw -= weight;
        }
        chosen
    };

    let hand_non_wounds = hand_len - hand_wounds;
    canonical_shuffle(&mut non_wounds, rng);
    let rest_non_wounds = non_wounds.split_off(hand_non_wounds);
    let rest_wounds = wounds.split_off(hand_wounds);

    let mut new_hand = Vec::with_capacity(hand_len);
    new_hand.append(&mut non_wounds);
    new_hand.append(&mut wounds);
    rng.shuffle(&mut new_hand);

    let mut rest = Vec::with_capacity(deck_len + sparing_len);
    rest.extend(rest_non_wounds);
    rest.extend(rest_wounds);
    rng.shuffle(&mut rest);

    *sparing_power_stored = rest.split_off(deck_len);
    *deck = rest;
    *hand = new_hand;
}

fn determinize_shared_decks(det: &mut GameState, observer_idx: usize, rng: &mut RngState) {
    determinize_spell_pool(det, observer_idx, rng);
    determinize_advanced_action_pool(det, observer_idx, rng);
    determinize_unit_pool(det, observer_idx, rng);
    canonical_shuffle(&mut det.decks.elite_unit_deck, rng);
    determinize_artifact_pool(det, observer_idx, rng);
    canonical_shuffle(&mut det.faction_tokens.elementalist_draw, rng);
    canonical_shuffle(&mut det.faction_tokens.dark_crusaders_draw, rng);
}

fn determinize_spell_pool(det: &mut GameState, observer_idx: usize, rng: &mut RngState) {
    let opp_hld_lens: Vec<(usize, usize)> = det
        .players
        .iter()
        .enumerate()
        .filter_map(|(j, p)| {
            if j == observer_idx {
                return None;
            }
            match &p.pending.active {
                Some(ActivePending::HigherLevelDraft(d)) if !d.drawn_spells.is_empty() => {
                    Some((j, d.drawn_spells.len()))
                }
                _ => None,
            }
        })
        .collect();
    if opp_hld_lens.is_empty() {
        canonical_shuffle(&mut det.decks.spell_deck, rng);
        return;
    }

    let deck_len = det.decks.spell_deck.len();
    let extra: usize = opp_hld_lens.iter().map(|&(_, len)| len).sum();
    let mut pool = Vec::with_capacity(deck_len + extra);
    pool.append(&mut det.decks.spell_deck);
    for &(j, _) in &opp_hld_lens {
        if let Some(ActivePending::HigherLevelDraft(ref mut d)) = det.players[j].pending.active {
            pool.append(&mut d.drawn_spells);
        }
    }
    canonical_shuffle(&mut pool, rng);
    let mut iter = pool.into_iter();
    det.decks.spell_deck = iter.by_ref().take(deck_len).collect();
    for (j, len) in opp_hld_lens {
        if let Some(ActivePending::HigherLevelDraft(ref mut d)) = det.players[j].pending.active {
            d.drawn_spells = iter.by_ref().take(len).collect();
        }
    }
}

fn determinize_unit_pool(det: &mut GameState, observer_idx: usize, rng: &mut RngState) {
    let opp_hld_lens: Vec<(usize, usize)> = det
        .players
        .iter()
        .enumerate()
        .filter_map(|(j, p)| {
            if j == observer_idx {
                return None;
            }
            match &p.pending.active {
                Some(ActivePending::HigherLevelDraft(d)) if !d.drawn_units.is_empty() => {
                    Some((j, d.drawn_units.len()))
                }
                _ => None,
            }
        })
        .collect();
    if opp_hld_lens.is_empty() {
        canonical_shuffle(&mut det.decks.unit_deck, rng);
        return;
    }

    let deck_len = det.decks.unit_deck.len();
    let extra: usize = opp_hld_lens.iter().map(|&(_, len)| len).sum();
    let mut pool = Vec::with_capacity(deck_len + extra);
    pool.append(&mut det.decks.unit_deck);
    for &(j, _) in &opp_hld_lens {
        if let Some(ActivePending::HigherLevelDraft(ref mut d)) = det.players[j].pending.active {
            pool.append(&mut d.drawn_units);
        }
    }
    canonical_shuffle(&mut pool, rng);
    let mut iter = pool.into_iter();
    det.decks.unit_deck = iter.by_ref().take(deck_len).collect();
    for (j, len) in opp_hld_lens {
        if let Some(ActivePending::HigherLevelDraft(ref mut d)) = det.players[j].pending.active {
            d.drawn_units = iter.by_ref().take(len).collect();
        }
    }
}

fn determinize_artifact_pool(det: &mut GameState, observer_idx: usize, rng: &mut RngState) {
    let mut opp_sel_lens: Vec<(usize, usize)> = Vec::new();
    let mut opp_hld_lens: Vec<(usize, usize)> = Vec::new();
    for (j, p) in det.players.iter().enumerate() {
        if j == observer_idx {
            continue;
        }
        match &p.pending.active {
            Some(ActivePending::ArtifactSelection(sel)) if !sel.choices.is_empty() => {
                opp_sel_lens.push((j, sel.choices.len()));
            }
            Some(ActivePending::HigherLevelDraft(d)) if !d.drawn_artifacts.is_empty() => {
                opp_hld_lens.push((j, d.drawn_artifacts.len()));
            }
            _ => {}
        }
    }

    // Unconditional shuffle is a 0-RNG no-op when `artifact_deck` is empty, while still
    // shuffling non-empty decks on legacy saves or returned-artifact states.
    if opp_sel_lens.is_empty() && opp_hld_lens.is_empty() {
        canonical_shuffle(&mut det.decks.artifact_deck, rng);
        return;
    }

    let deck_len = det.decks.artifact_deck.len();
    let extra: usize = opp_sel_lens
        .iter()
        .chain(&opp_hld_lens)
        .map(|&(_, len)| len)
        .sum();
    let mut pool = Vec::with_capacity(deck_len + extra);
    pool.append(&mut det.decks.artifact_deck);
    for &(j, _) in &opp_sel_lens {
        if let Some(ActivePending::ArtifactSelection(ref mut sel)) = det.players[j].pending.active {
            pool.extend(sel.choices.drain(..));
        }
    }
    for &(j, _) in &opp_hld_lens {
        if let Some(ActivePending::HigherLevelDraft(ref mut d)) = det.players[j].pending.active {
            pool.append(&mut d.drawn_artifacts);
        }
    }

    canonical_shuffle(&mut pool, rng);
    let mut iter = pool.into_iter();
    det.decks.artifact_deck = iter.by_ref().take(deck_len).collect();
    for (j, len) in opp_sel_lens {
        if let Some(ActivePending::ArtifactSelection(ref mut sel)) = det.players[j].pending.active {
            sel.choices.extend(iter.by_ref().take(len));
        }
    }
    for (j, len) in opp_hld_lens {
        if let Some(ActivePending::HigherLevelDraft(ref mut d)) = det.players[j].pending.active {
            d.drawn_artifacts = iter.by_ref().take(len).collect();
        }
    }
}

fn determinize_advanced_action_pool(
    det: &mut GameState,
    observer_idx: usize,
    rng: &mut RngState,
) {
    let aa_deck_len = det.decks.advanced_action_deck.len();
    let opp_drafted_lens: Vec<(usize, usize)> = det
        .players
        .iter()
        .enumerate()
        .filter(|&(j, p)| j != observer_idx && !p.drafted_aa_cards.is_empty())
        .map(|(j, p)| (j, p.drafted_aa_cards.len()))
        .collect();
    let opp_initial_hand_lens: Vec<(usize, usize)> = det
        .initial_aa_draft
        .as_ref()
        .map(|draft| {
            draft
                .hands
                .iter()
                .enumerate()
                .filter(|&(j, h)| j != observer_idx && !h.is_empty())
                .map(|(j, h)| (j, h.len()))
                .collect()
        })
        .unwrap_or_default();
    let opp_hld_lens: Vec<(usize, usize)> = det
        .players
        .iter()
        .enumerate()
        .filter_map(|(j, p)| {
            if j == observer_idx {
                return None;
            }
            match &p.pending.active {
                Some(ActivePending::HigherLevelDraft(d)) if !d.drawn_aas.is_empty() => {
                    Some((j, d.drawn_aas.len()))
                }
                _ => None,
            }
        })
        .collect();

    if opp_drafted_lens.is_empty() && opp_initial_hand_lens.is_empty() && opp_hld_lens.is_empty() {
        canonical_shuffle(&mut det.decks.advanced_action_deck, rng);
        return;
    }

    let extra: usize = opp_drafted_lens
        .iter()
        .chain(&opp_initial_hand_lens)
        .chain(&opp_hld_lens)
        .map(|&(_, len)| len)
        .sum();
    let mut pool = Vec::with_capacity(aa_deck_len + extra);
    pool.append(&mut det.decks.advanced_action_deck);
    for &(j, _) in &opp_drafted_lens {
        pool.append(&mut det.players[j].drafted_aa_cards);
    }
    if let Some(ref mut draft) = det.initial_aa_draft {
        for &(j, _) in &opp_initial_hand_lens {
            pool.append(&mut draft.hands[j]);
        }
    }
    for &(j, _) in &opp_hld_lens {
        if let Some(ActivePending::HigherLevelDraft(ref mut d)) = det.players[j].pending.active {
            pool.append(&mut d.drawn_aas);
        }
    }

    canonical_shuffle(&mut pool, rng);
    let mut iter = pool.into_iter();
    det.decks.advanced_action_deck = iter.by_ref().take(aa_deck_len).collect();
    for (j, len) in opp_drafted_lens {
        det.players[j].drafted_aa_cards = iter.by_ref().take(len).collect();
    }
    if let Some(ref mut draft) = det.initial_aa_draft {
        for (j, len) in opp_initial_hand_lens {
            draft.hands[j] = iter.by_ref().take(len).collect();
        }
    }
    for (j, len) in opp_hld_lens {
        if let Some(ActivePending::HigherLevelDraft(ref mut d)) = det.players[j].pending.active {
            d.drawn_aas = iter.by_ref().take(len).collect();
        }
    }
}

fn determinize_tile_deck(det: &mut GameState, rng: &mut RngState) {
    let config = &det.scenario_config;
    canonical_shuffle(&mut det.map.tile_deck.countryside, rng);
    canonical_shuffle(&mut det.map.tile_deck.city_colors, rng);

    let core = &mut det.map.tile_deck.core;
    if core.len() <= 1 {
        return;
    }

    // Mirrors `mk_data::tiles::create_tile_deck`: Quest and predefined-pool scenarios
    // shuffle all remaining Core/City tiles together as one flat stack.
    if config.volkare_quest.is_some()
        || !config.predefined_countryside_tiles.is_empty()
        || !config.predefined_core_tiles.is_empty()
    {
        canonical_shuffle(core, rng);
        return;
    }

    // WHY: `create_tile_deck` places `CoreVolkare` in the city suffix whenever
    // `volkare_camp_tile.is_city_replacement()` (including Lost Relic where
    // `destroyed_cities` is true), and in the non-city prefix for `RequiredInCoreDeck`.
    let volkare_in_city_suffix = config.volkare_camp_tile.is_city_replacement();
    let is_city_slot =
        |tile: TileId| is_city_tile(tile) || (volkare_in_city_suffix && tile == TileId::CoreVolkare);

    let split_idx = core.iter().position(|&t| is_city_slot(t)).unwrap_or(core.len());
    let (non_city_prefix, city_suffix) = core.split_at_mut(split_idx);
    canonical_shuffle(non_city_prefix, rng);

    let fixed_cities = !config.fixed_city_tiles.is_empty()
        && matches!(
            config.volkare_camp_tile,
            VolkareCampTileMode::Excluded | VolkareCampTileMode::RequiredInCoreDeck
        );
    if fixed_cities {
        return;
    }

    if config.volkare_camp_tile == VolkareCampTileMode::CityReplacementFinalChallenge
        && city_suffix.last() == Some(&TileId::CoreVolkare)
    {
        let shuffle_len = city_suffix.len().saturating_sub(1);
        canonical_shuffle(&mut city_suffix[..shuffle_len], rng);
    } else {
        canonical_shuffle(city_suffix, rng);
    }
}

/// Deterministic ordering key for `(EnemyColor, Option<Faction>)` buckets.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct EnemyBucketKey {
    color_ord: u8,
    faction: Option<Faction>,
}

impl EnemyBucketKey {
    fn new(color: EnemyColor, faction: Option<Faction>) -> Self {
        let color_ord = match color {
            EnemyColor::Green => 0,
            EnemyColor::Red => 1,
            EnemyColor::Brown => 2,
            EnemyColor::Violet => 3,
            EnemyColor::Gray => 4,
            EnemyColor::White => 5,
        };
        Self { color_ord, faction }
    }
}

#[derive(Debug, Clone)]
enum HiddenEnemySlot {
    MapHex { key: String, enemy_idx: usize },
    VolkareArmy { token_idx: usize },
    GhostlyBrown,
    GhostlyRed,
}

fn token_printed_faction(token_id: &EnemyTokenId) -> Option<Faction> {
    get_enemy(&enemy_id_from_token(token_id)).and_then(|def| def.faction)
}

fn faction_draw_pile_mut(
    piles: &mut FactionEnemyPiles,
    color: EnemyColor,
) -> Option<&mut Vec<EnemyTokenId>> {
    match color {
        EnemyColor::Green => Some(&mut piles.green_draw),
        EnemyColor::Brown => Some(&mut piles.brown_draw),
        EnemyColor::Red => Some(&mut piles.red_draw),
        EnemyColor::Gray | EnemyColor::Violet | EnemyColor::White => None,
    }
}

fn bucket_draw_pile_mut(
    det: &mut GameState,
    color: EnemyColor,
    faction: Option<Faction>,
) -> Option<&mut Vec<EnemyTokenId>> {
    match faction {
        None => Some(det.enemy_tokens.piles_mut(color).0),
        Some(f) => det
            .enemy_tokens
            .faction_piles
            .get_mut(&f)
            .and_then(|fp| faction_draw_pile_mut(fp, color)),
    }
}

fn determinize_enemy_tokens(det: &mut GameState, observer_id: &PlayerId, rng: &mut RngState) {
    let faction_sorted = det.enemy_tokens.is_faction_sorted();

    // Observer-scouted face-down tokens are known to the observer and must stay pinned.
    let observer_pinned: BTreeSet<EnemyTokenId> = det
        .active_modifiers
        .iter()
        .filter(|m| m.created_by_player_id == *observer_id)
        .filter_map(|m| match &m.effect {
            ModifierEffect::ScoutFameBonus { token_id, .. } => Some(token_id.clone()),
            _ => None,
        })
        .collect();

    let mut bucket_slots: BTreeMap<EnemyBucketKey, Vec<(HiddenEnemySlot, EnemyTokenId)>> =
        BTreeMap::new();
    let mut bucket_meta: BTreeMap<EnemyBucketKey, (EnemyColor, Option<Faction>)> = BTreeMap::new();

    // Pre-register every active draw pile bucket so draw piles without hidden board slots
    // still shuffle deterministically in canonical order.
    for color in ALL_ENEMY_COLORS {
        let key = EnemyBucketKey::new(color, None);
        bucket_meta.insert(key, (color, None));
    }
    if faction_sorted {
        for &faction in det.enemy_tokens.faction_piles.keys() {
            for color in [EnemyColor::Green, EnemyColor::Brown, EnemyColor::Red] {
                let key = EnemyBucketKey::new(color, Some(faction));
                bucket_meta.insert(key, (color, Some(faction)));
            }
        }
    }

    let bucket_for = |color: EnemyColor, token_id: &EnemyTokenId| {
        let faction = faction_sorted.then(|| token_printed_faction(token_id)).flatten();
        (EnemyBucketKey::new(color, faction), (color, faction))
    };

    // Collect hidden map hex enemies (skipping sentinel substitute tokens and observer pins).
    for (hex_key, hex) in &det.map.hexes {
        for (enemy_idx, enemy) in hex.enemies.iter().enumerate() {
            if enemy.is_revealed
                || enemy.token_id.as_str() == SUBSTITUTE_BROWN_TOKEN_ID
                || observer_pinned.contains(&enemy.token_id)
            {
                continue;
            }
            let (bkey, meta) = bucket_for(enemy.color, &enemy.token_id);
            bucket_meta.entry(bkey).or_insert(meta);
            bucket_slots
                .entry(bkey)
                .or_default()
                .push((
                    HiddenEnemySlot::MapHex {
                        key: hex_key.clone(),
                        enemy_idx,
                    },
                    enemy.token_id.clone(),
                ));
        }
    }

    // Collect hidden Volkare army tokens.
    if let Some(army) = det.volkare.as_ref().and_then(|v| v.army.as_ref()) {
        for (token_idx, enemy) in army.tokens.iter().enumerate() {
            if enemy.is_revealed || observer_pinned.contains(&enemy.token_id) {
                continue;
            }
            let (bkey, meta) = bucket_for(enemy.color, &enemy.token_id);
            bucket_meta.entry(bkey).or_insert(meta);
            bucket_slots
                .entry(bkey)
                .or_default()
                .push((HiddenEnemySlot::VolkareArmy { token_idx }, enemy.token_id.clone()));
        }
    }

    // Collect face-down Ghostly Attacks tokens.
    if let Some(ref ga) = det.ghostly_attacks {
        if let Some(ref tid) = ga.brown_token {
            if !observer_pinned.contains(tid) {
                let (bkey, meta) = bucket_for(EnemyColor::Brown, tid);
                bucket_meta.entry(bkey).or_insert(meta);
                bucket_slots
                    .entry(bkey)
                    .or_default()
                    .push((HiddenEnemySlot::GhostlyBrown, tid.clone()));
            }
        }
        if let Some(ref tid) = ga.red_token {
            if !observer_pinned.contains(tid) {
                let (bkey, meta) = bucket_for(EnemyColor::Red, tid);
                bucket_meta.entry(bkey).or_insert(meta);
                bucket_slots
                    .entry(bkey)
                    .or_default()
                    .push((HiddenEnemySlot::GhostlyRed, tid.clone()));
            }
        }
    }

    // Shuffle each bucket's hidden slots together with its matching draw pile and record
    // slot replacements so hidden internal references stay aligned.
    let mut old_to_new: BTreeMap<EnemyTokenId, EnemyTokenId> = BTreeMap::new();

    for (bkey, (color, faction)) in bucket_meta {
        let slots = bucket_slots.remove(&bkey).unwrap_or_default();
        let draw_start = bucket_draw_pile_mut(det, color, faction)
            .map(|draw| usize::from(draw.first().is_some_and(|t| observer_pinned.contains(t))))
            .unwrap_or(0);
        let draw_pool_len = bucket_draw_pile_mut(det, color, faction)
            .map(|draw| draw.len().saturating_sub(draw_start))
            .unwrap_or(0);

        let total = slots.len() + draw_pool_len;
        if total <= 1 {
            continue;
        }

        let mut pool = Vec::with_capacity(total);
        for (_, tid) in &slots {
            pool.push(tid.clone());
        }
        let old_draw_top = bucket_draw_pile_mut(det, color, faction).and_then(|draw| {
            let unpinned_top = (draw_start == 0).then(|| draw.first().cloned()).flatten();
            pool.extend(draw.drain(draw_start..));
            unpinned_top
        });

        canonical_shuffle(&mut pool, rng);
        let mut iter = pool.into_iter();

        for (slot, old_tid) in slots {
            let new_tid = iter.next().expect("pool length matches slots + draw");
            old_to_new.insert(old_tid, new_tid.clone());
            match slot {
                HiddenEnemySlot::MapHex { key, enemy_idx } => {
                    if let Some(hex) = det.map.hexes.get_mut(&key) {
                        hex.enemies[enemy_idx].token_id = new_tid;
                    }
                }
                HiddenEnemySlot::VolkareArmy { token_idx } => {
                    if let Some(army) = det.volkare.as_mut().and_then(|v| v.army.as_mut()) {
                        army.tokens[token_idx].token_id = new_tid;
                    }
                }
                HiddenEnemySlot::GhostlyBrown => {
                    if let Some(ref mut ga) = det.ghostly_attacks {
                        ga.brown_token = Some(new_tid);
                    }
                }
                HiddenEnemySlot::GhostlyRed => {
                    if let Some(ref mut ga) = det.ghostly_attacks {
                        ga.red_token = Some(new_tid);
                    }
                }
            }
        }

        if let Some(draw) = bucket_draw_pile_mut(det, color, faction) {
            draw.extend(iter);
            if let (Some(old_top), Some(new_top)) = (old_draw_top, draw.first()) {
                old_to_new.insert(old_top, new_top.clone());
            }
        }
    }

    if !old_to_new.is_empty() {
        // Remap opponent-owned ScoutFameBonus modifiers whose peeked hidden slot changed.
        for modifier in &mut det.active_modifiers {
            if modifier.created_by_player_id == *observer_id {
                continue;
            }
            if let ModifierEffect::ScoutFameBonus { token_id, .. } = &mut modifier.effect {
                if let Some(new_tid) = old_to_new.get(token_id) {
                    *token_id = new_tid.clone();
                }
            }
        }

        // WHY: PendingVolkareAttack and CooperativeAssault snapshot unrevealed troop/garrison
        // token IDs before combat begins; keep them synchronized with the resampled slots so
        // forward rollouts never fail troop/garrison validation.
        if let Some(ref mut pva) = det.pending_volkare_attack {
            for tid in &mut pva.troop_token_ids {
                if let Some(new_tid) = old_to_new.get(tid) {
                    *tid = new_tid.clone();
                }
            }
        }
        if let Some(ref mut coop) = det.cooperative_assault {
            for participant in &mut coop.participants {
                for tid in &mut participant.assigned_garrison_tokens {
                    if let Some(new_tid) = old_to_new.get(tid) {
                        *tid = new_tid.clone();
                    }
                }
            }
        }
    }

    // WHY: Cooperative city assault deals garrison tokens secretly across participants until
    // each participant enters the city (FAQ S14). Reshuffle unentered participants' assignments
    // unconditionally so neither Daytime revealed garrisons nor Nighttime multi-color city
    // mixes leak which participant received which tokens.
    if let Some(ref mut coop) = det.cooperative_assault {
        let unentered_lens: Vec<(usize, usize)> = coop
            .participants
            .iter()
            .enumerate()
            .filter(|(_, p)| !p.entered && !p.assigned_garrison_tokens.is_empty())
            .map(|(idx, p)| (idx, p.assigned_garrison_tokens.len()))
            .collect();
        let total: usize = unentered_lens.iter().map(|&(_, len)| len).sum();
        if total > 1 {
            let mut pool = Vec::with_capacity(total);
            for &(idx, _) in &unentered_lens {
                pool.append(&mut coop.participants[idx].assigned_garrison_tokens);
            }
            canonical_shuffle(&mut pool, rng);
            let mut iter = pool.into_iter();
            for (idx, len) in unentered_lens {
                coop.participants[idx].assigned_garrison_tokens =
                    iter.by_ref().take(len).collect();
            }
        }
    }
}

fn determinize_ruins_tokens(det: &mut GameState, rng: &mut RngState) {
    let mut hidden_keys: Vec<String> = Vec::new();
    let mut pool: Vec<RuinsTokenId> = Vec::new();

    for (hex_key, hex) in &det.map.hexes {
        if let Some(ref rt) = hex.ruins_token {
            if !rt.is_revealed {
                hidden_keys.push(hex_key.clone());
                pool.push(rt.token_id.clone());
            }
        }
    }

    pool.append(&mut det.ruins_tokens.draw);
    canonical_shuffle(&mut pool, rng);

    let mut iter = pool.into_iter();
    for hex_key in hidden_keys {
        if let Some(rt) = det
            .map
            .hexes
            .get_mut(&hex_key)
            .and_then(|h| h.ruins_token.as_mut())
        {
            rt.token_id = iter.next().expect("pool length matches hidden ruins + draw");
        }
    }
    det.ruins_tokens.draw = iter.collect();
}

fn determinize_dummy_player(det: &mut GameState, rng: &mut RngState) {
    let Some(ref mut dummy) = det.dummy_player else {
        return;
    };
    canonical_shuffle(&mut dummy.deck, rng);
    let keep = dummy.current_turn_index.min(dummy.precomputed_turns.len());
    dummy.precomputed_turns.truncate(keep);
    let remaining = crate::dummy_player::precompute_dummy_turns(dummy);
    dummy.precomputed_turns.extend(remaining);
}

fn determinize_volkare(det: &mut GameState, rng: &mut RngState) {
    let Some(ref mut volkare) = det.volkare else {
        return;
    };
    canonical_shuffle(&mut volkare.deed_deck, rng);
    canonical_shuffle(&mut volkare.extra_hero_skills, rng);
}

const RULED_OUT_WHITE_COLORS: [ManaColor; 5] = [
    ManaColor::Red,
    ManaColor::Blue,
    ManaColor::Green,
    ManaColor::Gold,
    ManaColor::Black,
];

const RULED_OUT_RED_COLORS: [ManaColor; 4] = [
    ManaColor::Blue,
    ManaColor::Green,
    ManaColor::Gold,
    ManaColor::Black,
];

fn determinize_interactive_combat(det: &mut GameState, observer_id: &PlayerId, rng: &mut RngState) {
    let Some(ic) = det
        .combat
        .as_deref_mut()
        .and_then(|c| c.interactive_combat.as_mut())
    else {
        return;
    };
    if ic.overseer_id == *observer_id || ic.selected_color.is_none() {
        return;
    }
    let candidates: &[ManaColor] = match ic.reveal_status {
        InteractiveCombatRevealStatus::RuledOutWhite => &RULED_OUT_WHITE_COLORS,
        InteractiveCombatRevealStatus::RuledOutRed => &RULED_OUT_RED_COLORS,
        InteractiveCombatRevealStatus::AwaitingSelection
        | InteractiveCombatRevealStatus::Revealed => return,
    };
    if let Some(idx) = rng.random_index(candidates.len()) {
        ic.selected_color = Some(candidates[idx]);
    }
}
